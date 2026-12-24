use clap::Subcommand;

use crate::agent_command::AgentCommand;
use crate::attention_command::AttentionCommand;
use crate::project_command::ProjectCommand;
use crate::queue_command::QueueCommand;
use crate::review_command::ReviewCommand;
use crate::session_command::SessionCommand;
use crate::stats_command::StatsCommand;
use crate::task_command::TaskCommand;
use crate::worktree_command::WorktreeCommand;

#[derive(Debug, Subcommand)]
pub enum Command {
    #[command(subcommand, about = "Projects the daemon works on")]
    Project(ProjectCommand),
    #[command(subcommand, about = "Agents of the shared config")]
    Agent(AgentCommand),
    #[command(subcommand, about = "Tasks and their steps")]
    Task(TaskCommand),
    #[command(subcommand, about = "Messages to the agent and the mode of the step")]
    Session(SessionCommand),
    #[command(subcommand, about = "Messages that are not sent to the agent yet")]
    Queue(QueueCommand),
    #[command(subcommand, about = "What waits for you")]
    Attention(AttentionCommand),
    #[command(subcommand, about = "Review of the step that waits for approval")]
    Review(ReviewCommand),
    #[command(subcommand, about = "Statistics folded from the journals")]
    Stats(StatsCommand),
    #[command(subcommand, about = "Working copies of the tasks")]
    Worktree(WorktreeCommand),
    #[command(about = "Print the events of the journals")]
    Feed {
        #[arg(long, value_name = "NAME", help = "Only the events of this project")]
        project: Option<String>,
        #[arg(
            long,
            value_name = "EVENT",
            requires = "project",
            help = "Only the events after the event with this number"
        )]
        after: Option<u64>,
        #[arg(long, help = "Keep printing new events until interrupted")]
        follow: bool,
    },
}
