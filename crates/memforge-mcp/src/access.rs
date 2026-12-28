//! Which processes an agent may reach.

use memforge_core::{
    Error, IdentityMatch, Platform, ProcessId, ProcessIdentity, ProcessInfo, ProcessMemory, Result,
};

enum Rule {
    /// Any process with this name, also after a restart.
    Name(String),
    /// One run of a process.
    Process(ProcessIdentity),
}

pub struct Access(Vec<Rule>);

impl Access {
    pub fn new(platform: &dyn Platform, allowed: &[String]) -> Result<Self> {
        let rules = allowed.iter().map(|text| {
            let text = text.trim();
            if text.is_empty() {
                return Err(Error::InvalidInput(
                    "the name of an allowed process is empty".into(),
                ));
            }
            let Ok(pid) = text.parse() else {
                return Ok(Rule::Name(text.into()));
            };
            let identity = platform.process(ProcessId::new(pid))?.identity();
            if identity.start_time.is_none() {
                return Err(Error::InvalidInput(format!(
                    "it is unknown when {identity} was started, so another process could take \
                     over its pid; allow it by its name"
                )));
            }
            Ok(Rule::Process(identity))
        });
        let rules: Vec<Rule> = rules.collect::<Result<_>>()?;
        if rules.is_empty() {
            return Err(Error::InvalidInput(
                "at least one process has to be allowed".into(),
            ));
        }
        Ok(Self(rules))
    }

    fn permits(&self, process: &ProcessInfo) -> bool {
        self.0.iter().any(|rule| match rule {
            Rule::Name(name) => name.eq_ignore_ascii_case(&process.name),
            Rule::Process(identity) => identity.compare(&process.identity()) == IdentityMatch::Same,
        })
    }

    /// The allowed processes that are running.
    pub fn processes(&self, platform: &dyn Platform) -> Result<Vec<ProcessInfo>> {
        let mut processes = platform.processes()?;
        processes.retain(|process| self.permits(process));
        Ok(processes)
    }

    /// The run of a process that `pid` stands for, if it is an allowed one.
    pub fn check(&self, platform: &dyn Platform, pid: ProcessId) -> Result<ProcessIdentity> {
        match platform.process(pid) {
            Ok(process) if self.permits(&process) => Ok(process.identity()),
            // Whether another process exists is none of the agent's business.
            Ok(_) | Err(Error::ProcessNotFound(_)) => Err(Error::InvalidInput(format!(
                "{pid} is not the pid of a running process that the user allowed; \
                 list_processes shows them"
            ))),
            Err(error) => Err(error),
        }
    }

    /// Attaches for reading.
    pub fn open(&self, platform: &dyn Platform, pid: ProcessId) -> Result<Box<dyn ProcessMemory>> {
        let expected = self.check(platform, pid)?;
        let memory = platform.attach(pid)?;
        // The pid can change hands between the check and attaching.
        let actual = memory.process().identity();
        if expected.compare(&actual) != IdentityMatch::Same {
            return Err(Error::ProcessMismatch { expected, actual });
        }
        Ok(memory)
    }
}
