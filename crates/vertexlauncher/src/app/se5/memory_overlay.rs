//! The memory debug overlay, switched on in Settings: how much RAM the launcher's heaps and thread stacks hold, and how much
//! graphics memory it uses, split by kind of allocation. Floats in the top-right corner like the frame graph, without taking
//! the pointer. The figures are re-read a few times a second so they stay legible.

use vertex_i18n::tr;

use vertex_shell::sturdy::diagnostics::{RamUsage, ram_usage};
use vertex_shell::sturdy::glam::Vec2;
use vertex_shell::sturdy::rhi::{AllocationKind, GpuMemoryReport, MemoryBudget};
use vertex_shell::sturdy::ui::{
    AlignX, AlignY, AttachPoint, Border, ChildAlignment, Clip, CornerRadius, Direction, ElementDesc, ElementScope, FloatTarget, Floating,
    Padding, Sizing, Ui,
};

use super::kit::{self, Kit, TextRole};

const PANEL_WIDTH: f32 = 360.0;
const MARGIN: f32 = 12.0;
const TITLE_BAR: f32 = 40.0;
const BAR_WIDTH: f32 = 110.0;
const BAR_HEIGHT: f32 = 8.0;
/// The most heap accounts and allocation kinds listed; the rest are summed into one "more" row.
const MAX_ROWS: usize = 8;
const REFRESH_SECONDS: f32 = 0.25;

/// What one reading of the engine's memory found.
#[derive(Default)]
struct Snapshot {
    ram: RamUsage,
    budget: Option<MemoryBudget>,
    gpu: Option<GpuMemoryReport>,
}

#[derive(Default)]
pub struct MemoryOverlay {
    snapshot: Option<Snapshot>,
    since_refresh: f32,
}

impl MemoryOverlay {
    /// Re-reads the memory figures when due and draws the overlay in the top-right corner.
    pub fn show(&mut self, ui: &mut Ui<'_>, kit: &Kit, delta_seconds: f32) {
        self.since_refresh += delta_seconds;
        if self.snapshot.is_none() || self.since_refresh >= REFRESH_SECONDS {
            self.since_refresh = 0.0;
            self.snapshot = Some(read_snapshot(ui));
        }
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        let _column = ui.element(
            &ElementDesc::new()
                .id("memory-overlay".into())
                .width(Sizing::Fixed(PANEL_WIDTH))
                .height(Sizing::Fit)
                .direction(Direction::TopToBottom)
                .child_gap(kit::SPACE_SM)
                .floating(Some(Floating {
                    element_attach_point: AttachPoint::RightTop,
                    parent_attach_point: AttachPoint::RightTop,
                    offset: Vec2::new(-MARGIN, TITLE_BAR + MARGIN),
                    z_index: 1400,
                    // Look, don't touch: whatever is underneath stays clickable.
                    capture_pointer: false,
                    ..Floating::new(FloatTarget::Root)
                })),
        );
        ram_card(ui, kit, &snapshot.ram);
        vram_card(ui, kit, snapshot);
    }
}

fn read_snapshot(ui: &mut Ui<'_>) -> Snapshot {
    let mut engine = ui.engine();
    let rhi = engine.rhi();
    Snapshot {
        ram: ram_usage(),
        budget: rhi.memory_budget(),
        gpu: rhi.memory_report(),
    }
}

fn card(ui: &mut Ui<'_>, kit: &Kit, id: &str) -> ElementScope {
    ui.element(
        &ElementDesc::new()
            .id(id.into())
            .width(Sizing::Grow)
            .height(Sizing::Fit)
            .direction(Direction::TopToBottom)
            .child_gap(kit::SPACE_XS)
            .padding(Padding::all(kit::SPACE_SM))
            .background(kit.palette.bg_dark.with_w(0.88))
            .corner_radius(CornerRadius::all(8.0))
            .border(Border::all(kit.palette.border_muted, 1)),
    )
}

fn human(bytes: u64) -> String {
    launcher_ui::screens::instance_api::human_bytes(bytes)
}

/// Heaps, thread stacks and everything else the OS counts as resident, then the heap's named shares.
fn ram_card(ui: &mut Ui<'_>, kit: &Kit, ram: &RamUsage) {
    let _card = card(ui, kit, "memory-overlay::ram");
    kit.text(ui, TextRole::Body, &tr!("RAM  ({resident} resident)", resident = human(ram.resident_bytes)));
    let resident = ram.resident_bytes.max(1);
    bar_row(ui, kit, &tr!("Heap"), ram.heap_bytes(), resident);
    bar_row(ui, kit, &tr!("Stacks"), ram.stack_bytes(), resident);
    bar_row(ui, kit, &tr!("Other"), ram.other_bytes(), resident);
    let unregistered = ram.unregistered_threads();
    if unregistered > 0 {
        kit.text(
            ui,
            TextRole::Muted,
            &tr!("{count} threads have no registered stack", count = unregistered),
        );
    }
    if ram.accounts.is_empty() {
        return;
    }
    kit.text(ui, TextRole::Muted, &tr!("Heap by owner"));
    let mut accounts: Vec<(&str, u64)> = ram.accounts.iter().map(|account| (account.name.as_str(), account.bytes)).collect();
    accounts.sort_by(|a, b| b.1.cmp(&a.1));
    let heap = ram.heap_bytes().max(1);
    listed_rows(ui, kit, &accounts, heap);
}

/// Device memory in use of its total, then the tracked allocations by kind.
fn vram_card(ui: &mut Ui<'_>, kit: &Kit, snapshot: &Snapshot) {
    let _card = card(ui, kit, "memory-overlay::vram");
    kit.text(ui, TextRole::Body, &tr!("Graphics memory"));
    let total = snapshot.budget.as_ref().map_or(0, MemoryBudget::device_local_size);
    if let Some(budget) = snapshot.budget.as_ref().filter(|_| total > 0) {
        bar_row(ui, kit, &tr!("VRAM used"), budget.device_local_usage(), total);
        kit.text(ui, TextRole::Muted, &tr!("of {total}", total = human(total)));
    }
    let Some(gpu) = &snapshot.gpu else {
        if total == 0 {
            kit.text(ui, TextRole::Muted, &tr!("This graphics backend does not report memory."));
        }
        return;
    };
    kit.text(
        ui,
        TextRole::Muted,
        &tr!(
            "{count} allocations tracked, {bytes} (peak {peak})",
            count = gpu.live_count,
            bytes = human(gpu.live_bytes),
            peak = human(gpu.peak_bytes)
        ),
    );
    let mut kinds: Vec<(&str, u64)> = AllocationKind::ALL
        .iter()
        .map(|kind| (kind.name(), gpu.totals(*kind).live_bytes))
        .filter(|(_, bytes)| *bytes > 0)
        .collect();
    kinds.sort_by(|a, b| b.1.cmp(&a.1));
    listed_rows(ui, kit, &kinds, gpu.live_bytes.max(1));
    let untracked = gpu.untracked_bytes();
    if untracked != 0 {
        kit.text(
            ui,
            TextRole::Muted,
            &tr!("{bytes} held by the allocator without being tracked", bytes = human(untracked.unsigned_abs())),
        );
    }
}

/// The largest `MAX_ROWS` entries as bars out of `whole`, the rest summed into one row.
fn listed_rows(ui: &mut Ui<'_>, kit: &Kit, entries: &[(&str, u64)], whole: u64) {
    for (name, bytes) in entries.iter().take(MAX_ROWS) {
        bar_row(ui, kit, name, *bytes, whole);
    }
    if entries.len() > MAX_ROWS {
        let rest: u64 = entries[MAX_ROWS..].iter().map(|(_, bytes)| bytes).sum();
        bar_row(ui, kit, &tr!("{count} more", count = entries.len() - MAX_ROWS), rest, whole);
    }
}

/// A name, a bar showing `bytes` out of `whole`, and the size. The bar warms up as it fills.
fn bar_row(ui: &mut Ui<'_>, kit: &Kit, name: &str, bytes: u64, whole: u64) {
    let _row = ui.element(
        &ElementDesc::new()
            .width(Sizing::Grow)
            .height(Sizing::Fit)
            .direction(Direction::LeftToRight)
            .child_gap(kit::SPACE_SM)
            .align(ChildAlignment::new(AlignX::Left, AlignY::Center)),
    );
    {
        let _name = ui.element(&ElementDesc::new().width(Sizing::Grow).height(Sizing::Fit).clip(Clip::horizontal()));
        kit.text_clipped(ui, TextRole::Body, name, PANEL_WIDTH - BAR_WIDTH - 110.0);
    }
    let fraction = (bytes as f64 / whole.max(1) as f64).clamp(0.0, 1.0) as f32;
    let color = if fraction > 0.9 {
        kit.palette.danger
    } else if fraction > 0.75 {
        kit.palette.warning
    } else {
        kit.palette.primary
    };
    {
        let _track = ui.element(
            &ElementDesc::new()
                .width(Sizing::Fixed(BAR_WIDTH))
                .height(Sizing::Fixed(BAR_HEIGHT))
                .background(kit.palette.bg_light.with_w(0.5))
                .corner_radius(CornerRadius::all(3.0)),
        );
        drop(
            ui.element(
                &ElementDesc::new()
                    .width(Sizing::Fixed((BAR_WIDTH * fraction).max(1.0)))
                    .height(Sizing::Fixed(BAR_HEIGHT))
                    .background(color)
                    .corner_radius(CornerRadius::all(3.0)),
            ),
        );
    }
    kit.text(ui, TextRole::Muted, &format!("{:>9}", human(bytes)));
}
