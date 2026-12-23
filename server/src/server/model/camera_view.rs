#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct CameraView {
    pub outdoor_yaw: i32,
    pub outdoor_pitch: i32,
    pub outdoor_distance: i32,
    pub indoor_yaw: i32,
    pub indoor_pitch: i32,
    pub indoor_distance: i32,
}
