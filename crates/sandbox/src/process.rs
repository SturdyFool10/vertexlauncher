use std::io;
use std::process::{Child, ExitStatus};

/// A running game: an ordinary child process, or (on Windows) one inside the sandbox's container. The launcher only asks it the
/// four things it asks of any child.
pub enum GameProcess {
    Plain(Child),
    #[cfg(windows)]
    Container(crate::windows::ContainerChild),
}

impl From<Child> for GameProcess {
    fn from(child: Child) -> Self {
        Self::Plain(child)
    }
}

impl GameProcess {
    pub fn id(&self) -> u32 {
        match self {
            Self::Plain(child) => child.id(),
            #[cfg(windows)]
            Self::Container(child) => child.id(),
        }
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        match self {
            Self::Plain(child) => child.try_wait(),
            #[cfg(windows)]
            Self::Container(child) => child.try_wait(),
        }
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        match self {
            Self::Plain(child) => child.wait(),
            #[cfg(windows)]
            Self::Container(child) => child.wait(),
        }
    }

    pub fn kill(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(child) => child.kill(),
            #[cfg(windows)]
            Self::Container(child) => child.kill(),
        }
    }
}
