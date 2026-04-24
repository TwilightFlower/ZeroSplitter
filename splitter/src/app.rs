use std::{fmt::Display, ops::Add};

use eframe::{
	App, Frame,
	egui::{Align, CentralPanel, Color32, ComboBox, Context, Id, Layout, Sense, Ui},
};
use egui::TopBottomPanel;
use egui_extras::{Column, TableBuilder};
use itertools::Itertools;

use crate::{
	Gamemode, Run, ZeroError, ZeroSplitter,
	config::CONFIG,
	run::SplitData,
	theme::{DARK_GREEN, DARK_ORANGE, DARKER_GREEN, DARKER_ORANGE, GREEN, LIGHT_ORANGE},
	ui::{category_maker_dialog, confirm_dialog},
	vanilla_descriptive_split_names, vanilla_split_names,
};

pub struct Options {
	pub names: bool,
	pub relative_score: bool,
	pub show_gold_split: bool,
	pub decorations: bool,
	pub show_options_menu: bool,
	pub columns_order: Vec<usize>,
	pub import_summed: bool,
}

impl Default for Options {
	fn default() -> Self {
		Self {
			names: false,
			relative_score: true,
			show_gold_split: true,
			decorations: true,
			show_options_menu: false,
			columns_order: vec![0, 1, 5, 9],
			import_summed: false,
		}
	}
}

impl App for ZeroSplitter {
	fn update(&mut self, ctx: &Context, _frame: &mut Frame) {
		while let Ok(data) = self.data_source.try_recv() {
			self.update_frame(data);
		}

		// Detect gamemode change persist between frames
		let prev_mode_id = Id::new("prev_mode");
		let cur_mode = self.categories.current().mode;
		if let Some(prev_mode) = ctx.data(|data| data.get_temp::<Gamemode>(prev_mode_id))
			&& prev_mode != cur_mode
		{
			let zoom_level = CONFIG.get().unwrap().zoom_level;
			let min_size = match self.categories.current().mode {
				Gamemode::GreenOrange => eframe::egui::Vec2 { x: 300.0, y: 300.0 },
				Gamemode::WhiteVanilla => eframe::egui::Vec2 { x: 300.0, y: 650.0 },
				Gamemode::BlackOnion => todo!(),
			};
			let size = ctx.used_size();
			ctx.send_viewport_cmd(eframe::egui::ViewportCommand::InnerSize(size));
			self.reset();
		}

		ctx.data_mut(|data| data.insert_temp(prev_mode_id, cur_mode));

		CentralPanel::default().show(ctx, |ui| {
			if !self.options.decorations
				&& ui
					.interact(ui.max_rect(), Id::new("window_drag"), Sense::drag())
					.dragged()
			{
				ctx.send_viewport_cmd(eframe::egui::ViewportCommand::StartDrag);
			}

			if self.options.show_options_menu {
				self.options_menu(ctx);
			};

			ui.with_layout(Layout::top_down_justified(Align::Min), |ui| {
				ui.horizontal_top(|ui| {
					ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
						if ui.button("⚙").clicked() {
							self.options.show_options_menu = true;
						}
					});
				});
				ui.horizontal(|ui| {
					if CONFIG.get().unwrap().decoration_button {
						let deco_toggle = ui
							.toggle_value(&mut self.options.decorations, "DECOR")
							.on_hover_text("Toggle the decoration (title bar...)");
						if deco_toggle.changed() && self.options.decorations {
							ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Decorations(true));
						} else if deco_toggle.changed() {
							ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Decorations(false));
						}
					}
				});
				ui.horizontal(|ui| {
					ui.label("Category: ");
					{
						let len = self.categories.len();
						let mut cat_idx = self.categories.current;
						ComboBox::from_label("")
							.show_index(ui, &mut cat_idx, len, |i| &self.categories.index(i).unwrap().name);
						if self.categories.current != cat_idx {
							self.end_run();
							self.categories.set_current(cat_idx, &self.db).unwrap();
						}
					}

					if ui.small_button("+").clicked() {
						self.waiting_for_category = true;
					}
					/*if ui.button("Delete").clicked() {
						self.waiting_for_confirm = true;
					}*/
					if ui.button("Rename").clicked() {
						self.waiting_for_rename = true;
					}
				});

				TopBottomPanel::bottom("footer")
					.show_separator_line(false)
					.show(ctx, |ui| {
						ui.label(format!(
							"Personal Best: {}",
							self.db.get_pb_run(&self.categories).map_or(0, |r| r.1)
						));
						ui.label(format!(
							"Sum of Best: {}",
							self.db.get_gold_splits(&self.categories).map_or(0, |s| s.iter().sum())
						));
					});

				if let Ok(data) = self.calculate_synthetic_data() {
					self.display_splits(
						ui,
						self.run.splits().unwrap(),
						self.run.current_split().unwrap_or_default(),
						data,
						self.categories.current().mode,
					);
				} else {
					ui.centered_and_justified(|ui| {
						ui.style_mut().interaction.selectable_labels = false;
						ui.label("Waiting for a run to start...")
					});
				};
			});
		});

		if self.waiting_for_category {
			if let Ok(new_category) = self.dialog_rx.try_recv() {
				if let Some(data) = new_category {
					self.categories.push(data.textbox, data.mode, &self.db).unwrap();
				}
				self.waiting_for_category = false;
			} else {
				category_maker_dialog(ctx, self.dialog_tx.clone(), "Enter new category name", true);
			}
		}

		if self.waiting_for_rename {
			if let Ok(rename_category) = self.dialog_rx.try_recv() {
				if let Some(data) = rename_category {
					self.categories.rename_current(&self.db, data.textbox).unwrap();
				}
				self.waiting_for_rename = false;
			} else {
				category_maker_dialog(ctx, self.dialog_tx.clone(), "Enter new name for category", false);
			}
		}

		if self.waiting_for_confirm {
			if let Ok(Some(confirmation)) = self.dialog_rx.try_recv() {
				if confirmation.textbox == "Deleted" {
					self.categories.delete_current(&self.db).unwrap();
				}
				self.waiting_for_confirm = false;
			} else {
				confirm_dialog(
					ctx,
					self.dialog_tx.clone(),
					format!(
						"Are you sure you want to delete category {}?",
						self.categories.current().name
					),
				);
			}
		}

		let size = ctx.used_size();
		ctx.send_viewport_cmd(eframe::egui::ViewportCommand::InnerSize(size));
	}

	fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
		if let Run::Active { .. } = self.run {
			self.save_splits();
		}
	}
}

#[derive(Clone, Copy)]
struct SyntheticData {
	gold_split: i32,
	pb_split: i32,
	summed_score: i32,
	summed_gold_split: i32,
	summed_pb_split: i32,
}

impl ZeroSplitter {
	fn calculate_synthetic_data(&self) -> Result<Vec<SyntheticData>, ZeroError> {
		let raw_splits = self.run.scores()?;

		let summed_score = running_total(raw_splits);

		let gold_splits = self.categories.get_golds().clone();
		let summed_gold_splits = running_total(gold_splits.clone());

		let pb_splits = self.categories.get_comparison().clone();
		let summed_pb_splits = running_total(pb_splits.clone());

		// Every iterator needs to be at least the length of the run; having extra should be OK
		Ok(itertools::multizip((
			summed_score.into_iter().pad_using(26, |_| 0),
			gold_splits.into_iter().pad_using(26, |_| 0),
			summed_gold_splits.into_iter().pad_using(26, |_| 0),
			pb_splits.into_iter().pad_using(26, |_| 0),
			summed_pb_splits.into_iter().pad_using(26, |_| 0),
		))
		.map(
			|(summed_score, gold_split, summed_gold_split, pb_split, summed_pb_split)| SyntheticData {
				gold_split,
				pb_split,
				summed_score,
				summed_gold_split,
				summed_pb_split,
			},
		)
		.collect())
	}

	/// Display data recieved from params. Only use the self reference for options/config if possible
	fn display_splits(
		&self,
		ui: &mut Ui,
		run_data: Vec<SplitData>,
		current_split: usize,
		synthetic_data: Vec<SyntheticData>,
		current_mode: Gamemode,
	) {
		ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);

		let min_col = CONFIG.get().unwrap().min_col;

		TableBuilder::new(ui)
			.columns(Column::auto().at_least(min_col), self.options.columns_order.len())
			.cell_layout(Layout::right_to_left(Align::Min))
			.scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
			.header(20.0, |mut row| {
				let headings = [
					"names",
					"best",
					"sum best",
					"PB",
					"sum PB",
					"diff",
					"sum diff",
					"best diff",
					"sum best diff",
					"score",
					"sum score",
					"P rank",
					"D rank",
					"mult",
					"bonus",
					"time",
					"frames",
					"cold",
					"drops",
				];

				for idx in self.options.columns_order.iter() {
					row.col(|ui| {
						ui.label(headings[*idx]);
					});
				}
			})
			.body(|body| {
				body.rows(20.0, run_data.len(), |mut row| {
					let n = row.index();
					let this_current = run_data[n];
					let this_synthetic = synthetic_data[n];

					// translate split number to stage/loop for GO
					let stage_n = (n & 3) + 1;
					let loop_n = (n >> 2) + 1;

					let names_col = Box::new(|ui: &mut Ui| {
						match current_mode {
							Gamemode::GreenOrange => ui.label(format!("{loop_n}-{stage_n}")),
							Gamemode::WhiteVanilla => {
								if self.options.names {
									ui.label(vanilla_descriptive_split_names(n))
								} else {
									ui.label(vanilla_split_names(n))
								}
							}
							Gamemode::BlackOnion => todo!(),
						};
					});

					let gold_col = Box::new(|ui: &mut Ui| {
						if this_synthetic.gold_split > 0 {
							ui.colored_label(GREEN, this_synthetic.gold_split.to_string());
						}
					});

					let summed_gold_col = Box::new(|ui: &mut Ui| {
						if this_synthetic.summed_gold_split > 0 {
							ui.colored_label(GREEN, this_synthetic.summed_gold_split.to_string());
						}
					});

					let pb_col = Box::new(|ui: &mut Ui| {
						if this_synthetic.gold_split > 0 {
							ui.colored_label(GREEN, this_synthetic.pb_split.to_string());
						}
					});

					let summed_pb_col = Box::new(|ui: &mut Ui| {
						if this_synthetic.gold_split > 0 {
							ui.colored_label(GREEN, this_synthetic.summed_pb_split.to_string());
						}
					});

					let diff_col = Box::new(|ui: &mut Ui| {
						if n < current_split {
							// past split, we should show a diff
							let diff = this_current.score - this_synthetic.pb_split;
							let diff_color = if diff > 0 {
								LIGHT_ORANGE
							} else if diff == 0 {
								Color32::WHITE
							} else {
								DARK_GREEN
							};
							ui.colored_label(diff_color, format!("{diff:+}"));
						}
					});

					let summed_diff_col = Box::new(|ui: &mut Ui| {
						if n < current_split {
							// past split, we should show a diff
							let summed_diff = this_synthetic.summed_score - this_synthetic.summed_pb_split;
							let diff = this_current.score - this_synthetic.pb_split;
							let diff_color = if summed_diff > 0 {
								if diff >= 0 { LIGHT_ORANGE } else { DARK_ORANGE }
							} else if summed_diff == 0 {
								Color32::WHITE
							} else {
								if diff >= 0 { DARK_GREEN } else { DARKER_GREEN }
							};
							ui.colored_label(diff_color, format!("{summed_diff:+}")); //TODO: re-add subcolors
						}
					});

					let gold_diff_col = Box::new(|ui: &mut Ui| {
						if n < current_split {
							// past split, we should show a diff
							let diff = this_current.score - this_synthetic.gold_split;
							let diff_color = if diff > 0 {
								LIGHT_ORANGE
							} else if diff == 0 {
								Color32::WHITE
							} else {
								DARK_GREEN
							};
							ui.colored_label(diff_color, format!("{diff:+}"));
						}
					});

					let summed_gold_diff_col = Box::new(|ui: &mut Ui| {
						if n < current_split {
							// past split, we should show a diff
							let summed_diff = this_synthetic.summed_score - this_synthetic.summed_gold_split;
							let diff = this_current.score - this_synthetic.gold_split;
							let diff_color = if summed_diff > 0 {
								if diff >= 0 { LIGHT_ORANGE } else { DARK_ORANGE }
							} else if summed_diff == 0 {
								Color32::WHITE
							} else {
								if diff >= 0 { DARK_GREEN } else { DARKER_GREEN }
							};
							ui.colored_label(diff_color, format!("{summed_diff:+}")); //TODO: re-add subcolors
						}
					});

					let scores_col = Box::new(|ui: &mut Ui| {
						ui.horizontal(|ui| {
							ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
								// Only write splits up to the current split
								if n <= current_split {
									// Set color of split (rightmost number)
									let split_color = if current_split == n && self.split_delay.is_none() {
										Color32::WHITE
									} else if this_current.score >= this_synthetic.gold_split {
										DARKER_ORANGE
									} else {
										DARK_ORANGE
									};

									ui.colored_label(split_color, this_current.score.to_string());
								} else {
									ui.colored_label(DARK_GREEN, "--");
								}
							});
						});
					});

					let summed_scores_col = Box::new(|ui: &mut Ui| {
						ui.horizontal(|ui| {
							ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
								// Only write splits up to the current split
								if n <= current_split {
									let split_color = if current_split == n && self.split_delay.is_none() {
										Color32::WHITE
									} else if this_synthetic.summed_score >= this_synthetic.summed_gold_split {
										DARKER_ORANGE
									} else {
										DARK_ORANGE
									};

									ui.colored_label(split_color, this_synthetic.summed_score.to_string());
								} else {
									ui.colored_label(DARK_GREEN, "--");
								}
							});
						});
					});

					let prank_col = Box::new(|ui: &mut Ui| {
						if this_current.pattern_rank > 0.0 {
							ui.colored_label(GREEN, format!("{}", this_current.pattern_rank));
						} else {
							ui.colored_label(DARK_GREEN, "--");
						}
					});

					let drank_col = Box::new(|ui: &mut Ui| {
						if this_current.dynamic_rank > 0.0 {
							ui.colored_label(GREEN, format!("{:.4}", this_current.dynamic_rank));
						} else {
							ui.colored_label(DARK_GREEN, "--");
						}
					});

					let timebonus_col = Box::new(|ui: &mut Ui| {
						if this_current.time_bonus > 0 {
							ui.colored_label(GREEN, format!("{}", this_current.time_bonus));
						} else {
							ui.colored_label(DARK_GREEN, "--");
						}
					});

					let time_col = Box::new(|ui: &mut Ui| {
						if this_current.time_frames > 0 {
							ui.colored_label(GREEN, format!("{:.2}", this_current.time_frames as f64 / 60.0));
						} else {
							ui.colored_label(DARK_GREEN, "--");
						}
					});

					let time_frames_col = Box::new(|ui: &mut Ui| {
						if this_current.time_frames > 0 {
							ui.colored_label(GREEN, format!("{}", this_current.time_frames));
						} else {
							ui.colored_label(DARK_GREEN, "--");
						}
					});

					let coldframes_col = Box::new(|ui: &mut Ui| {
						if this_current.coldframes > 0 {
							ui.colored_label(GREEN, format!("{}", this_current.coldframes));
						} else {
							ui.colored_label(DARK_GREEN, "--");
						}
					});

					let mult_drops_col = Box::new(|ui: &mut Ui| {
						if this_current.mult_drops > 0 {
							ui.colored_label(GREEN, format!("{}", this_current.mult_drops));
						} else {
							ui.colored_label(DARK_GREEN, "--");
						}
					});

					let mult_col = simple_col(this_current.mult);

					let mut columns: Vec<Box<dyn Fn(&mut Ui)>> = vec![
						names_col,
						gold_col,
						summed_gold_col,
						pb_col,
						summed_pb_col,
						diff_col,
						summed_diff_col,
						gold_diff_col,
						summed_gold_diff_col,
						scores_col,
						summed_scores_col,
						prank_col,
						drank_col,
						mult_col,
						timebonus_col,
						time_col,
						time_frames_col,
						coldframes_col,
						mult_drops_col,
					];

					for idx in self.options.columns_order.iter() {
						row.col(columns.get_mut(*idx).unwrap());
					}
				});
			});
	}
}

pub fn running_total<T>(mut input: Vec<T>) -> Vec<T>
where
	T: Add<Output = T> + Copy + Default,
{
	for i in 0..input.len() {
		input[i] = input[i] + i.checked_sub(1).map_or(T::default(), |j| input[j])
	}

	input
}

fn simple_col<T>(value: T) -> Box<impl Fn(&mut Ui)>
where
	T: Display + PartialOrd + Default + Copy,
{
	Box::new(move |ui: &mut Ui| {
		if value > T::default() {
			ui.colored_label(GREEN, format!("{}", value));
		} else {
			ui.colored_label(DARK_GREEN, "--");
		}
	})
}
