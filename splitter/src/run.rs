use common::FrameData;

use crate::{Gamemode, ZeroError};

#[derive(Debug, PartialEq)]
pub enum Run {
	Inactive,
	Active {
		difficulty: Gamemode,
		splits: Vec<SplitData>,
		score: i32,
		current_split: usize,
		split_base_score: i32,
	},
	Residual {
		difficulty: Gamemode,
		splits: Vec<SplitData>,
		score: i32,
	},
}

impl Run {
	fn current_data_mut(&mut self) -> &mut SplitData {
		if let Run::Active {
			current_split, splits, ..
		} = self
		{
			&mut splits[*current_split]
		} else {
			panic!()
		}
	}

	pub fn score(&self) -> Option<i32> {
		match *self {
			Run::Inactive => None,
			Run::Active { score, .. } => Some(score),
			Run::Residual { score, .. } => Some(score),
		}
	}

	pub fn scores(&self) -> Result<Vec<i32>, ZeroError> {
		match self {
			Run::Inactive => Err(ZeroError::RunInactive),
			Run::Active { splits, .. } => Ok(splits.iter().map(|x| x.score).collect()),
			Run::Residual { splits, .. } => Ok(splits.iter().map(|x| x.score).collect()),
		}
	}

	pub fn splits(&self) -> Result<Vec<SplitData>, ZeroError> {
		match self {
			Run::Inactive => Err(ZeroError::RunInactive),
			Run::Active { splits, .. } => Ok(splits.iter().map(|&s| s).collect()),
			Run::Residual { splits, .. } => Ok(splits.iter().map(|&s| s).collect()),
		}
	}

	/// Start a new run with the difficulty of the frame
	pub fn start(&mut self, frame: FrameData) {
		let mode = frame.difficulty.into();
		*self = Self::Active {
			difficulty: mode,
			splits: vec![Default::default(); mode.splits()],
			score: 0,
			current_split: 0,
			split_base_score: 0,
		};
	}

	/// End the run; turning an active run into a residual
	pub fn end(&mut self) {
		*self = match self {
			Run::Inactive => Run::Inactive,
			Run::Active {
				difficulty,
				splits,
				score,
				..
			} => Run::Residual {
				difficulty: *difficulty,
				splits: splits.clone(),
				score: *score,
			},
			Run::Residual { .. } => Run::Inactive,
		}
	}

	/// Abruptly cancel the run with no closing behavior. This destroys the data from the run.
	/// Use Zerosplitter::end_run() to write data to the database
	pub fn deactivate(&mut self) {
		*self = Self::Inactive
	}

	/// Reset the data of the run while keeping its inactive/active status.
	/// Deactivates a residual run
	pub fn reset(&mut self) {
		*self = match *self {
			Run::Inactive => Run::Inactive,
			Run::Active { difficulty, .. } => Run::Active {
				difficulty: difficulty,
				splits: vec![Default::default(); difficulty.splits()],
				score: 0,
				current_split: 0,
				split_base_score: 0,
			},
			Run::Residual { .. } => Run::Inactive,
		}
	}

	/// Integrate the data from the frame into the Run data.
	/// Call this one at the end of the split
	/// Stores score, mult, and rank
	pub fn update(&mut self, frame: FrameData) -> Result<(), ZeroError> {
		if let Self::Active {
			difficulty,
			splits,
			score,
			current_split,
			split_base_score,
		} = self
		{
			if *difficulty == Gamemode::from(frame.difficulty) {
				*score = frame.total_score();
				if *split_base_score > *score {
					*split_base_score = 0
				}
				let current_data = &mut splits[*current_split];
				current_data.score = frame.total_score() - *split_base_score;
				current_data.pattern_rank = frame.pattern_rank;
				current_data.dynamic_rank = frame.dynamic_rank;

				Ok(())
			} else {
				Err(ZeroError::DifficultyMismatch)
			}
		} else {
			Err(ZeroError::RunInactive)
		}
	}

	pub fn store_time(&mut self, frame: FrameData) -> Result<(), ZeroError> {
		if let Self::Active {
			splits, current_split, ..
		} = self
		{
			let current_data = &mut splits[*current_split];

			current_data.time_frames = frame.timer_wave * 60 + frame.timer_wave_frames as u32;
			current_data.coldframes = current_data.time_frames - frame.timer_wave_hotframes;
			let factr = 1_f32.max(1_f32 + ((frame.timer_wave_hotframes as f32 / 60_f32) - 1_f32));
			current_data.time_bonus = (0.5_f32 + (frame.timer_wave_bonus as f32 / factr) as f32).floor() as u32;

			Ok(())
		} else {
			Err(ZeroError::RunInactive)
		}
	}

	pub fn store_mult(&mut self, frame: FrameData) -> Result<(), ZeroError> {
		if let Self::Active {
			splits, current_split, ..
		} = self
		{
			let current_data = &mut splits[*current_split];

			current_data.mult = frame.multiplier_one;

			Ok(())
		} else {
			Err(ZeroError::RunInactive)
		}
	}

	pub fn split(&mut self) -> Result<(), ZeroError> {
		if let Self::Active {
			current_split,
			difficulty,
			score,
			split_base_score,
			..
		} = self
		{
			if *current_split < difficulty.splits() {
				*current_split += 1;
				*split_base_score = *score;
				Ok(())
			} else {
				Err(ZeroError::SplitOutOfRange)
			}
		} else {
			Err(ZeroError::RunInactive)
		}
	}

	pub fn set_split(&mut self, new_split: usize) -> Result<(), ZeroError> {
		if let Self::Active {
			current_split,
			difficulty,
			..
		} = self
		{
			if new_split < difficulty.splits() {
				*current_split = new_split;
				Ok(())
			} else {
				Err(ZeroError::SplitOutOfRange)
			}
		} else {
			Err(ZeroError::RunInactive)
		}
	}
	pub fn current_split(&self) -> Result<usize, ZeroError> {
		match self {
			Run::Inactive => Err(ZeroError::RunInactive),
			Run::Active { current_split, .. } => Ok(*current_split),
			Run::Residual { difficulty, .. } => Ok(difficulty.splits() + 1),
		}
	}

	pub fn is_active(&self) -> bool {
		match self {
			Run::Inactive => false,
			Run::Active { .. } => true,
			Run::Residual { .. } => false,
		}
	}

	pub fn bump_mult_drops(&mut self) {
		if let Run::Active { .. } = self {
			self.current_data_mut().mult_drops += 1
		}
	}
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitData {
	pub score: i32,
	pub mult: u32,
	pub pattern_rank: f32,
	pub dynamic_rank: f32,
	pub time_frames: u32,
	pub time_bonus: u32,
	pub coldframes: u32,
	pub mult_drops: u32,
}

impl SplitData {
	fn new(
		score: i32,
		mult: u32,
		pattern_rank: f32,
		dynamic_rank: f32,
		time_frames: u32,
		time_bonus: u32,
		cool_frames: u32,
		mult_drops: u32,
	) -> Self {
		Self {
			score,
			mult,
			pattern_rank,
			dynamic_rank,
			time_frames,
			time_bonus,
			coldframes: cool_frames,
			mult_drops,
		}
	}
}

impl Default for SplitData {
	fn default() -> Self {
		Self {
			score: Default::default(),
			mult: Default::default(),
			pattern_rank: Default::default(),
			dynamic_rank: Default::default(),
			time_frames: Default::default(),
			time_bonus: Default::default(),
			coldframes: Default::default(),
			mult_drops: Default::default(),
		}
	}
}
