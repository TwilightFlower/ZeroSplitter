use std::{
	fs::{File, OpenOptions, read_to_string},
	io::{Read, Write},
	sync::OnceLock,
};

use crate::{VERSION, ZeroSplitter, theme::DARK_GREEN};

use eframe::egui::{Context, Id, RichText, Separator, TextEdit, ViewportBuilder, ViewportId};
use toml::{Table, Value, value::Array};

use crate::{ZeroError, theme::GREEN, update::check_for_updates};

pub static CONFIG: OnceLock<Config> = OnceLock::new();

const CONFIG_PATH: &'static str = "config.toml";

pub fn load_config() -> Result<(), ZeroError> {
	let config_str = match read_to_string(CONFIG_PATH) {
		Ok(s) => s,
		Err(e) => match e.kind() {
			std::io::ErrorKind::NotFound => create_config()?,
			_ => return Err(ZeroError::IOError(e)),
		},
	};
	let table = config_str.parse::<Table>()?;

	let mut writer = OpenOptions::new().append(true).open(CONFIG_PATH)?;

	let config = Config {
		zoom_level: match table.get("zoom_level") {
			Some(Value::Float(f)) => *f as f32,
			None => {
				writer.write_all(include_bytes!("../assets/config_sections/zoom_level.toml"))?;
				1.0
			}
			_ => return Err(ZeroError::ConfigError("zoom_level".to_owned())),
		},
		decoration_button: match table.get("decoration_button") {
			Some(Value::Boolean(b)) => *b,
			None => {
				writer.write_all(include_bytes!("../assets/config_sections/decoration_button.toml"))?;
				false
			}
			_ => return Err(ZeroError::ConfigError("decoration_button".to_owned())),
		},
		check_for_updates: match table.get("check_for_updates") {
			Some(Value::Boolean(b)) => *b,
			None => {
				writer.write_all(include_bytes!("../assets/config_sections/check_for_updates.toml"))?;
				true
			}
			_ => return Err(ZeroError::ConfigError("check_for_updates".to_owned())),
		},
		min_col: match table.get("minimum_column_width") {
			Some(Value::Float(f)) => *f as f32,
			None => {
				writer.write_all(include_bytes!("../assets/config_sections/min_col.toml"))?;
				50.0
			}
			_ => return Err(ZeroError::ConfigError("min_col".to_owned())),
		},
		default_columns: match table.get("default_columns") {
			Some(Value::Array(a)) => a
				.into_iter()
				.filter_map(|v| {
					if let Value::Integer(i) = v {
						Some(*i as usize)
					} else {
						None
					}
				})
				.collect(),
			None => {
				writer.write_all(include_bytes!("../assets/config_sections/default_columns.toml"))?;
				Vec::from([0, 1, 5, 9])
			}
			_ => return Err(ZeroError::ConfigError("min_col".to_owned())),
		},
	};

	CONFIG.set(config).map_err(|_| ZeroError::StaticAlreadyInit)?;
	Ok(())
}

fn create_config() -> Result<String, ZeroError> {
	let mut file = File::create_new(CONFIG_PATH)?;
	file.write_all(include_bytes!("../assets/config_sections/heading.toml"))?;
	let mut ret = String::new();
	file.read_to_string(&mut ret)?;

	Ok(ret)
}

pub struct Config {
	pub zoom_level: f32,
	pub decoration_button: bool,
	pub check_for_updates: bool,
	pub min_col: f32,
	pub default_columns: Vec<usize>,
}

impl ZeroSplitter {
	pub fn options_menu(&mut self, ctx: &Context) -> () {
		ctx.show_viewport_immediate(
			ViewportId::from_hash_of("options_menu_viewport"),
			ViewportBuilder::default().with_title("Options"),
			|ctx, _| {
				eframe::egui::CentralPanel::default().show(ctx, |ui| {
					eframe::egui::ScrollArea::both().show(ui, |ui| {
						if CONFIG.get().unwrap().check_for_updates {
							// UPDATER
							ui.horizontal(|ui| {
								ui.label(RichText::new("Updater").color(GREEN).heading());
								ui.add(Separator::default().horizontal())
							});
							ui.horizontal(|ui| {
								let update_label_id = Id::new("update_label");
								if ui.button("Check for updates").clicked() {
									ctx.data_mut(|data| {
										data.insert_temp(
											update_label_id,
											match check_for_updates() {
												Ok(Some(url)) => format!("Update avaliable - {url}"),
												Ok(None) => format!("Up to date - {VERSION}"),
												Err(e) => format!("Failed to check for update - {e:?}"),
											},
										)
									});
								}
								ui.label(
									ctx.data(|data| data.get_temp::<String>(update_label_id))
										.unwrap_or_default(),
								);
							});
						};
						// EXTRA COLUMNS
						ui.horizontal(|ui| {
							ui.label(RichText::new("Column Selector").color(GREEN).heading());
							ui.add(Separator::default().horizontal())
						});

						ui.colored_label(DARK_GREEN, "Hover each column checkbox for descriptions");

						let mut col_checks = vec![false; 19];
						for col in self.options.columns_order.iter() {
							col_checks[*col] = true
						}

						// TODO: don't do this
						ui.checkbox(col_checks.get_mut(0).unwrap(), "names");
						ui.checkbox(col_checks.get_mut(1).unwrap(), "best")
							.on_hover_text("Your best score for each split");
						ui.checkbox(col_checks.get_mut(2).unwrap(), "summed best")
							.on_hover_text("Your best ever total score at this split");
						ui.checkbox(col_checks.get_mut(3).unwrap(), "PB")
							.on_hover_text("The score you got in each split of your PB");
						ui.checkbox(col_checks.get_mut(4).unwrap(), "summed PB")
							.on_hover_text("The total score you had at each split of your PB");
						ui.checkbox(col_checks.get_mut(5).unwrap(), "diff").on_hover_text(
							"The difference between your split score and the score for this split in your PB",
						);
						ui.checkbox(col_checks.get_mut(6).unwrap(), "summed diff")
							.on_hover_text(
								"The difference between your total score and the total score at this split in your PB",
							);
						ui.checkbox(col_checks.get_mut(7).unwrap(), "best diff").on_hover_text(
							"The difference between your split score and your best ever score for this split",
						);
						ui.checkbox(col_checks.get_mut(8).unwrap(), "summed best diff")
							.on_hover_text(
								"The difference between your total score and your best ever total score at this split",
							);
						ui.checkbox(col_checks.get_mut(9).unwrap(), "score");
						ui.checkbox(col_checks.get_mut(10).unwrap(), "summed score");
						ui.checkbox(col_checks.get_mut(11).unwrap(), "pattern rank");
						ui.checkbox(col_checks.get_mut(12).unwrap(), "dynamic rank");
						ui.checkbox(col_checks.get_mut(13).unwrap(), "mult (WV)");
						ui.checkbox(col_checks.get_mut(14).unwrap(), "time bonus (WV)");
						ui.checkbox(col_checks.get_mut(15).unwrap(), "time (WV)");
						ui.checkbox(col_checks.get_mut(16).unwrap(), "time (frames) (WV)");
						ui.checkbox(col_checks.get_mut(17).unwrap(), "coldframes (WV)")
							.on_hover_text(
								"The number of frames the time bonus countdown was paused due to killing all enemies",
							);
						ui.checkbox(col_checks.get_mut(18).unwrap(), "mult drops (GO)");

						self.options.columns_order = col_checks
							.iter()
							.enumerate()
							.filter_map(|(i, b)| b.then_some(i))
							.collect();

						// IMPORTER
						ui.horizontal(|ui| {
							ui.label(RichText::new("Importer").color(GREEN).heading());
							ui.add(Separator::default().horizontal())
						});
						// Category name
						let category_name_id = ui.label("Category name").id;
						let mut category_name = ctx
							.data(|data| data.get_temp::<String>(category_name_id))
							.unwrap_or_default();
						ui.add(TextEdit::singleline(&mut category_name));
						ctx.data_mut(|data| data.insert_temp(category_name_id, category_name.clone()));

						// Split data
						let splits_data_id = ui.label("Split scores").id;
						let mut run_string = ctx
							.data(|data| data.get_temp::<String>(splits_data_id))
							.unwrap_or_default();
						ui.add(if self.options.import_summed {
							TextEdit::multiline(&mut run_string)
								.hint_text("111, 333, 666, 1110, 1665, 2331, 3108, 3996")
						} else {
							TextEdit::multiline(&mut run_string).hint_text("111, 222, 333, 444, 555, 666, 777, 888")
						});
						ctx.data_mut(|data| data.insert_temp(splits_data_id, run_string.clone()));

						ui.checkbox(&mut self.options.import_summed, "Import summed score");

						if ui.button("IMPORT").clicked() {
							let splits = run_string
								.split(", ")
								.map(|s| s.parse().unwrap_or_default())
								.collect::<Vec<i32>>();
							match self
								.db
								.import_run(splits.clone(), &category_name, self.options.import_summed)
							{
								Ok(_) => {
									println!(
										"Successfully imported run with {} splits and total score {}",
										splits.len(),
										if self.options.import_summed {
											splits.iter().last().unwrap()
										} else {
											&splits.iter().sum::<i32>()
										}
									);
									run_string.clear();
								}
								Err(err) => println!("Import failed: {err}"),
							};
						};
					});
				});

				if ctx.input(|i| i.viewport().close_requested()) {
					self.options.show_options_menu = false
				};
			},
		);
	}
}
