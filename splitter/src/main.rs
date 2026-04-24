use std::{
	env,
	net::UdpSocket,
	sync::{
		OnceLock,
		mpsc::{self, Receiver, Sender},
	},
	thread,
	time::Duration,
};

use common::FrameData;
use eframe::{
	NativeOptions,
	egui::{Context, IconData, ThemePreference, ViewportBuilder},
};
use log::{debug, error};
use serde::{Deserialize, Serialize};

use crate::{app::Options, config::CONFIG, database::Database, run::Run, theme::zeroranger_visuals};

mod app;
mod config;
mod database;
mod hook;
mod run;
mod system;
mod theme;
mod ui;
mod update;

const VERSION: &str = env!("CARGO_PKG_VERSION");

static EGUI_CTX: OnceLock<Context> = OnceLock::new();

fn main() {
	config::load_config().unwrap();
	let zoom_level = CONFIG.get().unwrap().zoom_level;
	#[cfg(debug_assertions)]
	unsafe {
		env::set_var("RUST_BACKTRACE", "1");
	}

	pretty_env_logger::init();

	let options = NativeOptions {
		viewport: ViewportBuilder::default()
			.with_inner_size([300.0 * zoom_level, 300.0 * zoom_level])
			.with_icon(IconData::default())
			.with_title("ZeroSplitter"),

		..Default::default()
	};

	let (tx, rx) = mpsc::channel();

	thread::spawn(|| ipc_thread(tx));

	eframe::run_native(
		"ZeroSplitter",
		options,
		Box::new(|c| {
			let _ = EGUI_CTX.set(c.egui_ctx.clone());
			c.egui_ctx.set_theme(ThemePreference::Dark);
			c.egui_ctx.set_visuals(zeroranger_visuals());
			c.egui_ctx.set_zoom_factor(CONFIG.get().unwrap().zoom_level);
			Ok(Box::new(ZeroSplitter::load(rx)))
		}),
	)
	.unwrap();
}

fn ipc_thread(channel: Sender<FrameData>) {
	let socket = UdpSocket::bind("127.0.0.1:23888").expect("Binding socket");
	socket
		.set_read_timeout(Some(Duration::from_secs(1)))
		.expect("Setting socket timeout");

	let mut buf = [0; size_of::<FrameData>()];
	loop {
		while socket.recv(&mut buf).is_ok() {
			let data = FrameData::from_bytes(buf);
			let _ = channel.send(data);
			if let Some(ctx) = EGUI_CTX.get() {
				ctx.request_repaint();
			}
		}
		// timed out, hook the game
		hook::hook_zeroranger();
	}
}

struct ZeroSplitter {
	categories: CategoryManager,
	data_source: Receiver<FrameData>,
	last_frame: FrameData,
	run: Run,
	waiting_for_category: bool,
	waiting_for_rename: bool,
	waiting_for_confirm: bool,
	dialog_rx: Receiver<Option<EntryDialogData>>,
	dialog_tx: Sender<Option<EntryDialogData>>,
	split_delay: Option<u32>,
	start_delay: Option<u32>,
	db: Database,
	options: Options,
}

impl ZeroSplitter {
	fn new(data_source: Receiver<FrameData>, db: Database) -> Self {
		let (tx, rx) = mpsc::channel();
		let mut zerosplitter = Self {
			categories: CategoryManager::init(),
			data_source,
			last_frame: FrameData::default(),
			run: Run::Inactive,
			dialog_rx: rx,
			dialog_tx: tx,
			waiting_for_category: false,
			waiting_for_rename: false,
			waiting_for_confirm: false,
			split_delay: None,
			start_delay: None,
			db,
			options: Default::default(),
		};

		zerosplitter.categories.load(&zerosplitter.db).unwrap();
		zerosplitter.options.columns_order = CONFIG.get().unwrap().default_columns.clone();

		zerosplitter
	}

	fn load(data_source: Receiver<FrameData>) -> Self {
		let db = Database::init().unwrap();

		Self::new(data_source, db.clone())
	}

	fn save_splits(&mut self) {
		if self.run.is_active() && self.run.scores().unwrap()[0] > 0 {
			debug!("Saving splits");

			if let Err(err) = self.db.insert_run(&self.categories, &self.run) {
				error!("Error writing run to database: {err}");
			}
		}
	}

	fn update_frame(&mut self, frame: FrameData) {
		if self.run.is_active() && frame.is_menu() {
			self.end_run();
		}
		// Difficulty is ZR-speak for gamemode
		if frame.difficulty == 0 {
			self.update_greenorange(frame);
		} else if frame.difficulty == -1 {
			self.update_whitevanilla(frame);
		} else if frame.difficulty == 1 {
			// Black Onion placeholder
		}
		self.last_frame = frame;
	}

	fn update_greenorange(&mut self, frame: FrameData) {
		// Skip update if current category isn't Green Orange or if on menu
		if self.categories.current().mode != Gamemode::GreenOrange || frame.is_menu() {
			return;
		}

		let frame_split = frame
			.stage
			.checked_sub(1)
			.unwrap_or(0)
			.checked_sub(frame.game_loop)
			.unwrap_or(0) as usize;

		// Reset if we just left the menu or returned to 1-1
		if frame.stage != self.last_frame.stage && (self.last_frame.is_menu() || frame.is_first_stage()) {
			self.reset();
			self.run.start(frame);
			self.run.set_split(frame_split).unwrap();
			self.categories.refresh_caches(&self.db).unwrap();
		}

		if !frame.is_menu() && self.run.is_active() {
			if frame_split >= 8 {
				// TLB or credits
				return;
			}

			// check for mult halving, second conditional is for odd multiplier
			if frame.multiplier_one + 10 == (self.last_frame.multiplier_one + 10) / 2
				|| frame.multiplier_one + 9 == (self.last_frame.multiplier_one + 10) / 2
			{
				dbg!(frame.multiplier_one, self.last_frame.multiplier_one);
				self.run.bump_mult_drops();
			}

			// Split if necessary
			if (frame_split > self.run.current_split().unwrap()) && !self.last_frame.is_menu() {
				self.run.split().unwrap();
			}

			// Update run and split scores
			self.run.update(frame).unwrap();
		} else {
			// End the run if we're back on the menu
			// TODO make certain this is unreachable?
			self.end_run();
		}
	}

	fn update_whitevanilla(&mut self, frame: FrameData) {
		let last_frame = self.last_frame;
		// Skip update if current category isn't White Vanilla or if on menu or if in infinity
		if self.categories.current().mode != Gamemode::WhiteVanilla || frame.is_menu() || frame.special_mode == 1 {
			return;
		}

		// Reset if we returned to 1-1
		if frame.total_score() == 0 && last_frame.total_score() > 0 || last_frame.is_menu() {
			self.reset();
			self.start_delay = Some(1);
		}

		// Start run the frame after reset
		if let Some(start_delay) = self.start_delay {
			if start_delay >= 1 {
				self.start_delay = Some(start_delay - 1)
			} else {
				self.run.start(frame);
				self.run
					.set_split(match frame.stage {
						1 => 0,
						2 => 5,
						3 => 12,
						4 => 19,
						_ => panic!("Stage out of bounds! {}", frame.stage),
					})
					.unwrap();
				self.categories.refresh_caches(&self.db).unwrap();
				self.start_delay = None;
				return;
			}
		}

		// Run in progress
		if !frame.is_menu() && !(self.run == Run::Inactive) {
			// Operate within the 20-frame inconsistent window between splits
			// ~Frame 18: time bonus score applied
			if let Some(split_delay) = self.split_delay {
				self.split_delay = Some(split_delay + 1);
				// wait after the timer reset to get time bonus
				if split_delay == 20 {
					self.run.split().unwrap();
				} else if split_delay == 60 {
					self.run.store_mult(frame).unwrap();
					self.split_delay = None
				}
			} else {
				self.run.store_time(last_frame).unwrap();
			}

			// Split if necessary; score requirement prevents spurious splits after a reset
			if frame.timer_wave == 0 && self.last_frame.timer_wave != 0 && frame.total_score() > 0 {
				self.split_delay = Some(0);
			}

			// Update run and split scores
			self.run.update(frame).unwrap();
		} else if frame.is_menu() {
			// End the run if we're back on the menu
			// TODO make certain this is unreachable?
			self.end_run();
		}
	}

	fn reset(&mut self) {
		self.save_splits();
		self.run.reset();
	}

	fn end_run(&mut self) {
		self.save_splits();
		self.run.end();
	}
}

#[derive(PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Gamemode {
	GreenOrange,
	WhiteVanilla,
	BlackOnion,
}

impl Gamemode {
	fn splits(&self) -> usize {
		match self {
			Gamemode::GreenOrange => 8,
			Gamemode::WhiteVanilla => 26,
			Gamemode::BlackOnion => todo!(),
		}
	}
}

impl From<i8> for Gamemode {
	fn from(value: i8) -> Self {
		match value {
			-1 => Self::WhiteVanilla,
			0 => Self::GreenOrange,
			1 => panic!("illegal black onion detected"),
			_ => panic!(),
		}
	}
}
pub struct EntryDialogData {
	pub textbox: String,
	pub mode: Gamemode,
}

fn vanilla_split_names(split: usize) -> &'static str {
	[
		"1-1", "1-2", "1-3", "1-4", "Bonus 1", "2-1", "2-2", "2-3", "2-4", "2-5", "2-6", "Bonus 2", "3-1", "3-2",
		"3-3", "3-4", "3-5", "3-6", "Bonus 3", "4-1", "4-2", "4-3", "4-4", "4-5", "4-6", "Stage EX",
	][split]
}

fn vanilla_descriptive_split_names(split: usize) -> &'static str {
	[
		"Stage 1 Start", //0
		"Cloudoos",
		"Arc Adder",
		"Catastrophy",
		"Bonus 1",
		"Stage 2 Start", //5
		"Box Blockade",
		"Snake",
		"Artypo",
		"Skull Taxis",
		"2nd Apocalypse",
		"Bonus 2",
		"Stage 3 Start", //12
		"Crab Landing",
		"Plane",
		"Crab",
		"Tank",
		"Grapefruit",
		"Bonus 3",
		"Stage 4 Start", //19
		"Left Tunnel",
		"Maze",
		"Trains",
		"Knight Ships",
		"Orb Spewer",
		"Stage EX",
	][split]
}

#[derive(Debug, Default, Serialize, Deserialize, Clone, Copy)]
struct OldRun {
	splits: [i32; 8],
	score: i32,
}

// #[derive(Debug, Serialize, Deserialize, Clone)]
// struct Run {
// 	splits: Vec<i32>,
// 	score: i32,
// 	mode: Gamemode,
// 	active: bool
// }

// impl Run {
// 	fn new(mode: Gamemode) -> Self {
// 		Run {
// 			splits: vec![0; mode.splits()],
// 			score: 0,
// 			mode,
// 			active: false,
// 		}
// 	}

// 	fn start(&mut self, category: &CategoryManager) {
// 		if category.current().mode == self.mode {
// 			self.splits = vec![0; self.mode.splits()];
// 			self.score = 0;
// 			self.active = true
// 		}
// 	}

// 	fn stop(&mut self) {
// 		self.active = false
// 	}
// }

struct CategoryManager {
	categories: Vec<Category>,
	current: usize,
	comparison_cache: Vec<i32>,
	golds_cache: Vec<i32>,
}

impl CategoryManager {
	fn init() -> Self {
		CategoryManager {
			categories: Vec::new(),
			current: 0,
			comparison_cache: Vec::new(),
			golds_cache: Vec::new(),
		}
	}

	fn current(&self) -> &Category {
		&self.categories.get(self.current).unwrap()
	}

	fn current_mut(&mut self) -> &mut Category {
		&mut self.categories[self.current]
	}

	pub fn push(&mut self, name: String, mode: Gamemode, db: &Database) -> Result<(), ZeroError> {
		let id = db.insert_new_category(name.clone(), mode)?;
		self.categories.push(Category { name, mode, id });
		Ok(())
	}

	pub fn index(&self, index: usize) -> Option<&Category> {
		self.categories.get(index)
	}

	pub fn len(&self) -> usize {
		self.categories.len()
	}

	/// Populate the CategoryManager with data from the database
	pub fn load(&mut self, db: &Database) -> Result<(), ZeroError> {
		self.categories = db.get_categories()?;
		Ok(())
	}

	pub fn delete_current(&mut self, db: &Database) -> Result<usize, ZeroError> {
		if self.categories.len() > 1 {
			db.delete_category(self.categories.remove(self.current))
				.map_err(ZeroError::DatabaseError)
		} else {
			Err(ZeroError::Illegal)
		}
	}

	pub fn rename_current(&mut self, db: &Database, new_name: String) -> Result<usize, ZeroError> {
		self.current_mut().name = new_name.clone();
		db.rename_category(self.current(), new_name)
			.map_err(ZeroError::DatabaseError)
	}

	/// Sets the current selected category by index.
	/// Returns true if the category changed
	pub fn set_current(&mut self, new_idx: usize, db: &Database) -> Result<bool, ZeroError> {
		if new_idx == self.current {
			return Ok(false);
		} else if new_idx >= self.categories.len() {
			return Err(ZeroError::CategoryOutOfRange);
		}
		self.current = new_idx;
		self.refresh_comparison(db)?;
		self.refresh_golds(db)?;

		Ok(true)
	}

	pub fn get_comparison(&self) -> &Vec<i32> {
		if self.comparison_cache.len() == 0 {
			panic!()
		}
		&self.comparison_cache
	}

	pub fn get_golds(&self) -> &Vec<i32> {
		if self.golds_cache.len() == 0 {
			panic!()
		}
		&self.golds_cache
	}

	pub fn refresh_caches(&mut self, db: &Database) -> Result<(), ZeroError> {
		self.refresh_comparison(db)?;
		self.refresh_golds(db)
	}

	fn refresh_comparison(&mut self, db: &Database) -> Result<(), ZeroError> {
		self.comparison_cache = match db.get_pb_run(self) {
			Ok((scores, _, mode)) if mode == self.current().mode => scores,
			Ok(_) => return Err(ZeroError::DifficultyMismatch),
			Err(rusqlite::Error::QueryReturnedNoRows) => vec![0; self.current().mode.splits()],
			Err(e) => return Err(ZeroError::DatabaseError(e)),
		};
		Ok(())
	}

	fn refresh_golds(&mut self, db: &Database) -> Result<(), ZeroError> {
		self.golds_cache = match db.get_gold_splits(self) {
			Ok(scores) => scores,
			Err(rusqlite::Error::QueryReturnedNoRows) => vec![0; self.current().mode.splits()],
			Err(e) => return Err(ZeroError::DatabaseError(e)),
		};
		Ok(())
	}
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct Category {
	name: String,
	mode: Gamemode,
	id: i64,
}

#[derive(Debug)]
#[non_exhaustive]
#[allow(dead_code)]
enum ZeroError {
	Illegal,
	DatabaseError(rusqlite::Error),
	RunInactive,
	DifficultyMismatch,
	SplitOutOfRange,
	CategoryOutOfRange,
	IOError(std::io::Error),
	TOMLError(toml::de::Error),
	StaticAlreadyInit,
	ReqwestError(reqwest::Error),
	ParseError,
	ConfigError(String),
}

impl From<reqwest::Error> for ZeroError {
	fn from(value: reqwest::Error) -> Self {
		ZeroError::ReqwestError(value)
	}
}

impl From<rusqlite::Error> for ZeroError {
	fn from(value: rusqlite::Error) -> Self {
		ZeroError::DatabaseError(value)
	}
}

impl From<std::io::Error> for ZeroError {
	fn from(value: std::io::Error) -> Self {
		ZeroError::IOError(value)
	}
}

impl From<toml::de::Error> for ZeroError {
	fn from(value: toml::de::Error) -> Self {
		ZeroError::TOMLError(value)
	}
}
