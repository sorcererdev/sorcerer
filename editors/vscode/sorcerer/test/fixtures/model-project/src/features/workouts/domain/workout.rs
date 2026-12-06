crate::id_newtype!(WorkoutId);

pub struct Workout {
    id: WorkoutId,
    performed_on: time::Date,
    notes: Option<String>,
    entries: Vec<Entry>,
}

pub struct Entry {
    reps: u32,
}
