mod daemon_stage;

use daemon_stage::{DaemonStage, Place};
use rustix::process::getpriority_process;

const ADDED_BY_ARTELD: i32 = 6;
const ARTELD_BENEATH_ANOTHER: &str = "arteld-beneath-another";

fn assert_arteld_starts_beneath_another_arteld() {
    let added_by_the_other_arteld = (ADDED_BY_ARTELD - getpriority_process(None).unwrap()).max(0);
    let arteld = env!("CARGO_BIN_EXE_arteld");
    let stage_with_the_program = DaemonStage::new(arteld);
    stage_with_the_program.write_program(
        ARTELD_BENEATH_ANOTHER,
        &format!(r#"exec nice -n {added_by_the_other_arteld} "{arteld}" "$@""#),
    );
    let stage = DaemonStage::new(
        stage_with_the_program
            .programs_directory()
            .join(ARTELD_BENEATH_ANOTHER),
    );

    stage.start_daemon().stop();
}

#[test]
fn arteld_of_a_test_on_its_own_starts_beneath_another_arteld() {
    let _place = Place::on_its_own();

    assert_arteld_starts_beneath_another_arteld();
}

#[test]
fn arteld_of_a_test_that_leaves_no_process_starts_beneath_another_arteld() {
    let _place = Place::of_a_test_that_leaves_no_process();

    assert_arteld_starts_beneath_another_arteld();
}
