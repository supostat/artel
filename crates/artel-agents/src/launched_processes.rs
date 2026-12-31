use std::collections::{BTreeSet, HashMap, HashSet};
use std::io;
use std::mem;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sysinfo::Pid;

use super::process_lineage::ProcessLineage;
use super::processes_left_behind::ProcessesLeftBehind;
use super::running_processes::{running_processes, session_of};
use super::{LaunchOwner, LeftProcess, ProcessOrigin, SessionLeader, StartsASession};

const LOOKS_THAT_CATCH_A_PROCESS_REPLACED_BY_ITS_CHILD: usize = 2;

#[derive(Clone)]
pub struct LaunchedProcesses {
    launches: Arc<Mutex<Launches>>,
    niceness_threshold: i32,
}

#[derive(Clone)]
pub struct Launcher {
    launched_processes: LaunchedProcesses,
    owner: LaunchOwner,
}

#[derive(Default)]
struct Launches {
    by_session: HashMap<u32, Launch>,
    owners_of_the_ended: BTreeSet<LaunchOwner>,
    are_over: bool,
    may_have_left_somebody: bool,
}

struct Launch {
    leader: SessionLeader,
    owner: LaunchOwner,
}

impl Launcher {
    pub fn launch<Command: StartsASession>(&self, command: Command) -> io::Result<Command::Child> {
        let mut launches = self.launched_processes.launches_with_processes();
        if launches.are_over {
            return Err(io::Error::other("arteld is stopping and starts no process"));
        }
        let (leader, child) = command.start_a_session()?;
        launches.may_have_left_somebody = true;
        launches.by_session.insert(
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
    pub fn with_the_niceness_threshold(niceness_threshold: i32) -> Self {
        Self {
            launches: Arc::default(),
            niceness_threshold,
        }
    }

    pub fn go_on_after_an_earlier_daemon(&self) {
        self.launches().may_have_left_somebody = true;
    }

    pub fn left_processes(&self) -> Vec<LeftProcess> {
        let launches = self.launches_with_processes();
        if !launches.may_have_left_somebody {
            return Vec::new();
        }
        (0..LOOKS_THAT_CATCH_A_PROCESS_REPLACED_BY_ITS_CHILD)
            .map(|_look| {
                ProcessesLeftBehind::seen_now(self.niceness_threshold)
                    .except_those_under(|leader| launches.by_session.contains_key(&leader))
            })
            .find(|left| !left.is_empty())
            .unwrap_or_default()
    }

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
            .find_map(|leader| launches.by_session.get(leader))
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
        if lineage.niceness() >= self.niceness_threshold {
            return ProcessOrigin::RunsWithLoweredPriority;
        }
        ProcessOrigin::OutsideArtel
    }

    pub fn launch_nobody_any_more(&self) {
        self.launches().are_over = true;
    }

    pub fn nobody_is_at_work(&self) -> bool {
        self.launches_with_processes().by_session.is_empty()
    }

    pub fn nobody_worked_since_the_last_question(&self) -> bool {
        let launches = self.launches();
        launches.by_session.is_empty() && launches.owners_of_the_ended.is_empty()
    }

    pub fn owners_at_work_since_the_last_question(&self) -> BTreeSet<LaunchOwner> {
        let mut launches = self.launches_with_processes();
        let mut owners = mem::take(&mut launches.owners_of_the_ended);
        owners.extend(
            launches
                .by_session
                .values()
                .map(|launch| launch.owner.clone()),
        );
        owners
    }

    fn launches(&self) -> MutexGuard<'_, Launches> {
        self.launches.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn launches_with_processes(&self) -> MutexGuard<'_, Launches> {
        let mut launches = self.launches();
        launches.take_out(|_, launch| launch.leader.has_lost_its_pid_to_another_process());
        let mut sessions = launches.sessions_with_their_leader();
        for _look in 0..LOOKS_THAT_CATCH_A_PROCESS_REPLACED_BY_ITS_CHILD {
            if launches
                .by_session
                .keys()
                .all(|session| sessions.contains(session))
            {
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
        launches.take_out(|session, _| !sessions.contains(&session));
        launches
    }
}

impl Launches {
    fn sessions_with_their_leader(&self) -> HashSet<u32> {
        self.by_session
            .keys()
            .copied()
            .filter(|session| session_of(Pid::from_u32(*session)) == Some(*session))
            .collect()
    }

    fn take_out(&mut self, has_ended: impl Fn(u32, &Launch) -> bool) {
        let ended = self
            .by_session
            .extract_if(|session, launch| has_ended(*session, launch));
        self.owners_of_the_ended
            .extend(ended.map(|(_, launch)| launch.owner));
    }
}
