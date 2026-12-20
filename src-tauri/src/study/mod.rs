//! Study mode: the coach teaches openings (courses built from what masters
//! and players at the user's level actually play, checked by the engine),
//! middlegame tactics and typical positions, and endgames (practised
//! against the tablebase's perfect defence).
//!
//! - [`catalog`]: the openings offered;
//! - [`course`]: building a course and splitting it into lessons;
//! - [`lesson`]: a lesson's steps and words, for the interactive player;
//! - [`drill`]: spaced-repetition cards of the lessons learned;
//! - [`goals`] and [`practice`]: positions played out against the engine or
//!   the tablebase towards a goal ("win", "draw in 20", ...);
//! - [`endgames`]: the endgame curriculum;
//! - [`patterns`]: the Patterns track (motifs, mates, sacrifices, structures)
//!   and mastery per pattern; [`tactics`]: its lessons from the puzzle
//!   database; [`structure_drill`]: spotting structures in master games;
//!   [`flash`]: flash memory, rebuilding a master position seen briefly;
//! - [`import`]: Lichess studies imported by link;
//! - [`store`]: courses, lessons and results in the database;
//! - [`cache`]: answers from Lichess kept for offline use.

pub mod cache;
pub mod catalog;
pub mod course;
pub mod drill;
pub mod endgames;
pub mod flash;
pub mod goals;
pub mod import;
pub mod lesson;
pub mod patterns;
pub mod plans;
pub mod practice;
pub mod store;
pub mod structure_drill;
pub mod style;
pub mod tactics;
