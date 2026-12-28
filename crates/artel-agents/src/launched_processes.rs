use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::process_lineage::ProcessLineage;
use super::running_processes::{running_processes, session_of};
use super::{LaunchOwner, ProcessOrigin, SessionLeader, StartsASession};

const LOOKS_THAT_CATCH_A_PROCESS_REPLACED_BY_ITS_CHILD: usize = 2;

#[derive(Clone, Default)]
pub struct LaunchedProcesses {
    launches_by_session: Arc<Mutex<HashMap<u32, Launch>>>,
}

#[derive(Clone)]
pub struct Launcher {
    launched_processes: LaunchedProcesses,
    owner: LaunchOwner,
}

struct Launch {
    leader: SessionLeader,
    owner: LaunchOwner,
}

impl Launcher {
    pub fn launch<Command: StartsASession>(&self, command: Command) -> io::Result<Command::Child> {
        let mut launches = self.launched_processes.launches_with_processes();
        let (leader, child) = command.start_a_session()?;
        launches.insert(
            leader.pid,
            Launch {
                leader,
                owner: self.owner.clone(),
            },
        );
        Ok(child)
    }
}

impl LaunchedProcesses {
    pub fn launcher_for(&self, owner: LaunchOwner) -> Launcher {
        Launcher {
            launched_processes: self.clone(),
            owner,
        }
    }

    pub fn origin_of(&self, pid: u32) -> ProcessOrigin {
        let launches = self.launches_with_processes();
        let Some(lineage) = ProcessLineage::of(pid) else {
            return ProcessOrigin::Unidentified;
        };
        if let Some(launch) = lineage
            .leaders_and_keepers_nearest_first()
            .iter()
            .find_map(|leader| launches.get(leader))
        {
            return ProcessOrigin::Launched(launch.owner.clone());
        }
        if let Some(agent) = lineage.nearest_name_of_an_agent() {
            return ProcessOrigin::NamedAfterAnAgent { agent };
        }
        if lineage.contains(std::process::id()) {
            return ProcessOrigin::StartedByArteld;
        }
        if lineage.has_outlived_the_leader_of_its_session() {
            return ProcessOrigin::OutlivedTheLeaderOfItsSession;
        }
        ProcessOrigin::OutsideArtel
    }

    fn launches_with_processes(&self) -> MutexGuard<'_, HashMap<u32, Launch>> {
        let mut launches = self
            .launches_by_session
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        launches.retain(|_, launch| !launch.leader.has_lost_its_pid_to_another_process());
        let mut sessions = HashSet::new();
        for _look in 0..LOOKS_THAT_CATCH_A_PROCESS_REPLACED_BY_ITS_CHILD {
            if launches.keys().all(|session| sessions.contains(session)) {
                break;
            }
            sessions.extend(
                running_processes()
                    .processes()
                    .keys()
                    .copied()
                    .filter_map(session_of),
            );
        }
        launches.retain(|session, _| sessions.contains(session));
        launches
    }
}
