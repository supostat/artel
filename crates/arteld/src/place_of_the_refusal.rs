use artel_proto::TaskAddress;

#[derive(Clone)]
pub enum PlaceOfTheRefusal {
    Task(TaskAddress),
    Project(String),
    EveryProject,
}
