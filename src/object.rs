use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::Read;

/// A logical object name, including any enclosing containers.
#[derive(Clone, PartialEq, Eq)]
pub struct ObjectName {
    root: OsString,
    members: Vec<OsString>,
}

impl ObjectName {
    pub fn new(root: impl Into<OsString>) -> Self {
        Self {
            root: root.into(),
            members: Vec::new(),
        }
    }

    pub fn member(&self, name: impl Into<OsString>) -> Self {
        let mut child = self.clone();
        child.members.push(name.into());
        child
    }

    pub fn root(&self) -> &OsStr {
        &self.root
    }

    pub fn members(&self) -> &[OsString] {
        &self.members
    }
}

impl fmt::Debug for ObjectName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.root)?;
        for member in &self.members {
            write!(f, "!{:?}", member)?;
        }
        Ok(())
    }
}

/// An owned input that can be passed to a scanning worker.
pub struct ScanObject {
    name: ObjectName,
    reader: Box<dyn Read + Send>,
}

impl ScanObject {
    pub fn new(name: ObjectName, reader: impl Read + Send + 'static) -> Self {
        Self {
            name,
            reader: Box::new(reader),
        }
    }

    pub fn name(&self) -> &ObjectName {
        &self.name
    }

    pub fn into_parts(self) -> (ObjectName, Box<dyn Read + Send>) {
        (self.name, self.reader)
    }
}
