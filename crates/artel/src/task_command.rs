use std::path::PathBuf;

use artel_proto::TaskAddress;
use clap::{Args, Subcommand};

#[derive(Debug, Subcommand)]
pub enum TaskCommand {
    #[command(about = "Create a task from a workflow template")]
    Create {
        #[arg(help = "Name of the project")]
        project: String,
        #[arg(help = "Name of the workflow template")]
        workflow: String,
        #[arg(help = "Title of the task")]
        title: String,
        #[arg(
            long,
            value_name = "NAME",
            help = "Work on this existing local branch instead of a new one"
        )]
        branch: Option<String>,
    },
    #[command(
        about = "Go on with a closed task: a new task works on its remarks on the same branch"
    )]
    Reopen {
        #[arg(
            value_name = "PROJECT/NUMBER",
            help = "Address of the closed task; `artel review remark` adds remarks to it"
        )]
        task: TaskAddress,
        #[arg(
            long,
            value_name = "NAME",
            help = "Workflow template of the new task instead of the one of the closed task"
        )]
        workflow: Option<String>,
        #[arg(
            long,
            help = "Start from the last commit: the uncommitted changes stay in a checkpoint only"
        )]
        discard_changes: bool,
    },
    #[command(about = "List the tasks")]
    List {
        #[arg(long, value_name = "NAME", help = "Only the tasks of this project")]
        project: Option<String>,
    },
    #[command(about = "Show the steps of a task and the state of their gates")]
    Show {
        #[arg(value_name = "PROJECT/NUMBER", help = "Address of the task")]
        task: TaskAddress,
    },
    #[command(about = "Stop the running turn or gate, the step stays current")]
    Stop {
        #[arg(value_name = "PROJECT/NUMBER", help = "Address of the task")]
        task: TaskAddress,
    },
    #[command(about = "Close the task as abandoned")]
    Abandon {
        #[arg(value_name = "PROJECT/NUMBER", help = "Address of the task")]
        task: TaskAddress,
    },
    #[command(about = "Signal that the current step is ready for its gate")]
    SignalReady {
        #[arg(value_name = "PROJECT/NUMBER", help = "Address of the task")]
        task: TaskAddress,
    },
    #[command(about = "Skip the current step: its gate does not run")]
    Skip {
        #[arg(value_name = "PROJECT/NUMBER", help = "Address of the task")]
        task: TaskAddress,
    },
    #[command(about = "Return the task to a step it has reached: the step starts over")]
    Return {
        #[arg(value_name = "PROJECT/NUMBER", help = "Address of the task")]
        task: TaskAddress,
        #[arg(help = "The current step or an earlier one")]
        step: String,
        #[arg(long, value_name = "TEXT", help = "Remark for the agent of the step")]
        remark: Option<String>,
    },
    #[command(
        about = "Pause the task: the running work goes on to its end, no new work starts; `stop` interrupts it"
    )]
    Pause {
        #[arg(value_name = "PROJECT/NUMBER", help = "Address of the task")]
        task: TaskAddress,
    },
    #[command(about = "Go on with a paused task")]
    Resume {
        #[arg(value_name = "PROJECT/NUMBER", help = "Address of the task")]
        task: TaskAddress,
    },
    #[command(about = "Print the steps of a task as a file or take the changed file back")]
    Steps {
        #[arg(value_name = "PROJECT/NUMBER", help = "Address of the task")]
        task: TaskAddress,
        #[arg(
            long,
            value_name = "FILE",
            help = "Change the steps as this file says: the printed steps with your changes"
        )]
        from: Option<PathBuf>,
    },
    #[command(about = "Return the working copy to a restore point")]
    Restore {
        #[arg(value_name = "PROJECT/NUMBER", help = "Address of the task")]
        task: TaskAddress,
        #[command(flatten)]
        point: RestorePointArguments,
    },
}

#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
pub struct RestorePointArguments {
    #[arg(
        long,
        value_name = "TURN",
        help = "The point saved before the turn with this number"
    )]
    pub before_turn: Option<u64>,
    #[arg(
        long,
        value_name = "EVENT",
        help = "The point saved before an earlier restore, by the number of its event"
    )]
    pub before_restore: Option<u64>,
}
