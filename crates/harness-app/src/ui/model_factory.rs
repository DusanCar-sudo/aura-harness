//! Model factory — organized provider directory, automatic Coding/PAYG plan
//! setup, custom OpenAI-compatible providers, and concurrent live `/models`
//! fetching.

use std::collections::{BTreeMap, BTreeSet};

use egui::{RichText, Ui};
use harness_core::config::{load_api_key_named, CustomProvider};
use harness_core::keypool::{self, PoolSummary, SlotStatusKind};
use harness_core::models::{self, ModelInfo, ProviderGroup, ProviderPlan, ProviderSpec};

use crate::theme;
use crate::ui::row_button;

#[derive(Debug, Clone)]
pub struct KeySlotDraft {
    pub label: String,
    pub new_key: String,
    pub clear_saved: bool,
    pub has_saved: bool,
    pub masked_saved: String,
    pub enabled: bool,
    pub status: SlotStatusKind,
}

#[derive(Debug, Clone)]
pub struct KeySlotEdit {
    pub label: String,
    pub replacement_key: Option<String>,
    pub clear: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub enum ModelFactoryAction {
    OpenCodexSettings,
    Select(ModelInfo),
    UseManual {
        provider: String,
        id: String,
    },
    Refresh(String),
    RefreshAllReady,
    SaveProviderPlan {
        provider_id: String,
        api_key: String,
        base_url: String,
        api_key_env: String,
        base_url_env: String,
    },
    SaveKeyPool {
        provider_id: String,
        api_key_env: String,
        base_url: String,
        base_url_env: String,
        slots: Vec<KeySlotEdit>,
    },
    RotateKeyPool {
        provider_id: String,
        api_key_env: String,
    },
    ClearKeyCooldowns {
        provider_id: String,
        api_key_env: String,
    },
    SaveCustomProvider {
        provider: CustomProvider,
        api_key: String,
    },
    DeleteCustomProvider(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GroupFilter {
    #[default]
    All,
    Ready,
    Free,
    CodingPlan,
    Direct,
    Cloud,
    Local,
    Custom,
}

impl GroupFilter {
    const ALL: [Self; 8] = [
        Self::All,
        Self::Ready,
        Self::Free,
        Self::CodingPlan,
        Self::Direct,
        Self::Cloud,
        Self::Local,
        Self::Custom,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Ready => "Ready",
            Self::Free => "Free Tiers",
            Self::CodingPlan => "Coding Plans",
            Self::Direct => "Direct",
            Self::Cloud => "Cloud",
            Self::Local => "Local",
            Self::Custom => "Custom",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CapFilter {
    #[default]
    All,
    Free,
    Vision,
}

#[derive(Debug, Clone, Default)]
pub struct CustomDraft {
    pub id: String,
    pub name: String,
    pub plan: String,
    pub base_url: String,
    pub api_key_env: String,
    pub api_key: String,
    pub prefix: String,
    pub default_model: String,
}

impl CustomDraft {
    fn from_existing(p: &CustomProvider) -> Self {
        Self {
            id: p.id.clone(),
            name: p.name.clone(),
            plan: if p.plan.is_empty() {
                "Coding Plan".into()
            } else {
                p.plan.clone()
            },
            base_url: p.base_url.clone(),
            api_key_env: p.api_key_env.clone(),
            api_key: String::new(),
            prefix: p.prefix.clone(),
            default_model: p.default_model.clone(),
        }
    }

    fn fresh() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            plan: "Coding Plan".into(),
            base_url: String::new(),
            api_key_env: String::new(),
            api_key: String::new(),
            prefix: String::new(),
            default_model: String::new(),
        }
    }
}

pub struct ModelFactoryState {
    pub open: bool,
    pub provider_query: String,
    pub model_query: String,
    pub selected_provider: String,
    pub group_filter: GroupFilter,
    pub cap_filter: CapFilter,
    /// Live lists, keyed by provider family (built-in or custom id).
    pub live: BTreeMap<String, Vec<ModelInfo>>,
    /// Providers currently awaiting a `/models` response.
    pub fetching: BTreeSet<String>,
    /// Last fetch error per provider.
    pub errors: BTreeMap<String, String>,
    pub manual: String,
    /// Inline provider setup drawer (API key + Coding/PAYG plan endpoints).
    pub show_setup: bool,
    pub setup_plan_id: String,
    pub setup_api_key: String,
    pub setup_base_url: String,
    pub setup_prefix: String,
    /// Multi-account key pool drafts for the active setup env var.
    pub pool_env: String,
    pub pool_slots: Vec<KeySlotDraft>,
    pub pool_summaries: BTreeMap<String, PoolSummary>,
    pub custom_show_pool: bool,
    /// Creating or editing a custom OpenAI-compatible provider.
    pub adding_custom: bool,
    pub custom_draft: CustomDraft,
}

impl Default for ModelFactoryState {
    fn default() -> Self {
        let mut s = Self {
            open: false,
            provider_query: String::new(),
            model_query: String::new(),
            selected_provider: "deepseek".to_string(),
            group_filter: GroupFilter::All,
            cap_filter: CapFilter::All,
            live: BTreeMap::new(),
            fetching: BTreeSet::new(),
            errors: BTreeMap::new(),
            manual: String::new(),
            show_setup: false,
            setup_plan_id: String::new(),
            setup_api_key: String::new(),
            setup_base_url: String::new(),
            setup_prefix: String::new(),
            pool_env: String::new(),
            pool_slots: Vec::new(),
            pool_summaries: BTreeMap::new(),
            custom_show_pool: false,
            adding_custom: false,
            custom_draft: CustomDraft::fresh(),
        };
        s.sync_setup_fields("deepseek", &[]);
        s
    }
}

impl ModelFactoryState {
    /// Open on the provider that owns the current model.
    pub fn open_for(&mut self, model_id: &str, custom: &[CustomProvider]) {
        self.open = true;
        self.adding_custom = false;
        self.refresh_all_pool_summaries(custom);
        let owner = custom
            .iter()
            .find(|c| {
                let pfx = if c.prefix.trim().is_empty() {
                    format!("{}/", c.id.trim())
                } else {
                    c.prefix.trim().to_string()
                };
                !pfx.is_empty() && model_id.to_lowercase().starts_with(&pfx.to_lowercase())
            })
            .map(|c| c.id.clone())
            .unwrap_or_else(|| models::provider_for_model(model_id).to_string());
        self.selected_provider = owner.clone();
        self.manual = model_id.to_string();
        self.sync_setup_fields(&owner, custom);
    }

    pub fn open_free_pools(&mut self, custom: &[CustomProvider]) {
        self.open = true;
        self.adding_custom = false;
        self.group_filter = GroupFilter::Free;
        self.cap_filter = CapFilter::All;
        self.refresh_all_pool_summaries(custom);
        self.selected_provider = "kilocode".to_string();
        self.sync_setup_fields("kilocode", custom);
        self.show_setup = true;
    }

    pub fn refresh_all_pool_summaries(&mut self, custom: &[CustomProvider]) {
        self.pool_summaries.clear();
        for p in models::PROVIDERS {
            for env_name in p.env_keys {
                if !self.pool_summaries.contains_key(*env_name) {
                    self.pool_summaries
                        .insert((*env_name).to_string(), keypool::pool_summary_for_env(env_name));
                }
            }
            for plan in models::plans_for(p.id) {
                if !plan.api_key_env.is_empty()
                    && !self.pool_summaries.contains_key(plan.api_key_env)
                {
                    self.pool_summaries.insert(
                        plan.api_key_env.to_string(),
                        keypool::pool_summary_for_env(plan.api_key_env),
                    );
                }
            }
        }
        for c in custom {
            let env_name = c.api_key_env.trim();
            if !env_name.is_empty() && !self.pool_summaries.contains_key(env_name) {
                self.pool_summaries
                    .insert(env_name.to_string(), keypool::pool_summary_for_env(env_name));
            }
        }
        if !self.pool_env.is_empty() {
            let env = self.pool_env.clone();
            self.load_pool_for_env(&env);
        }
    }

    pub fn load_pool_for_env(&mut self, env_name: &str) {
        let env_name = env_name.trim();
        self.pool_env = env_name.to_string();
        self.pool_slots.clear();
        if env_name.is_empty() {
            return;
        }
        let summary = keypool::pool_summary_for_env(env_name);
        self.pool_slots = summary
            .slots
            .iter()
            .map(|s| KeySlotDraft {
                label: s.label.clone(),
                new_key: String::new(),
                clear_saved: false,
                has_saved: s.has_key,
                masked_saved: s.masked_key.clone(),
                enabled: s.enabled,
                status: s.status.clone(),
            })
            .collect();
        self.pool_summaries.insert(env_name.to_string(), summary);
    }

    pub fn sync_setup_fields(&mut self, provider_id: &str, custom: &[CustomProvider]) {
        self.setup_api_key.clear();
        if let Some(c) = custom.iter().find(|c| c.id == provider_id) {
            self.custom_draft = CustomDraft::from_existing(c);
            self.setup_base_url = c.base_url.clone();
            self.setup_prefix = c.prefix.clone();
            self.show_setup = false;
            self.custom_show_pool = false;
            self.load_pool_for_env(c.api_key_env.trim());
            return;
        }
        let plans = models::plans_for(provider_id);
        let active_plan = plans.first().copied();
        let key_env: String;
        if let Some(plan) = active_plan {
            self.setup_plan_id = plan.id.to_string();
            let saved_url = if plan.base_url_env.is_empty() {
                None
            } else {
                load_api_key_named(plan.base_url_env)
            };
            self.setup_base_url = saved_url
                .filter(|u| u.starts_with("http"))
                .unwrap_or_else(|| plan.base_url.to_string());
            self.setup_prefix = plan.prefix.to_string();
            key_env = plan.api_key_env.to_string();
        } else {
            self.setup_plan_id.clear();
            let spec_opt = models::provider(provider_id);
            self.setup_base_url = spec_opt.map(models::base_url_for).unwrap_or_default();
            self.setup_prefix = spec_opt.map(|p| p.prefix.to_string()).unwrap_or_default();
            key_env = spec_opt
                .and_then(|s| s.env_keys.first().copied())
                .unwrap_or("")
                .to_string();
        }
        self.load_pool_for_env(&key_env);
        if let Some(spec) = models::provider(provider_id) {
            self.show_setup = spec.id != "codex" && !spec.local && !models::is_configured(spec);
        }
    }

    pub fn models(&self, family: &str) -> Vec<ModelInfo> {
        self.live
            .get(family)
            .cloned()
            .unwrap_or_else(|| models::models_for(family))
    }

    pub fn all_known_models(&self, custom: &[CustomProvider]) -> Vec<ModelInfo> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        // Prefer freshly fetched live models first.
        for list in self.live.values() {
            for m in list {
                if seen.insert(m.id.clone()) {
                    out.push(m.clone());
                }
            }
        }
        for c in custom {
            if !c.default_model.trim().is_empty() {
                let pfx = if c.prefix.trim().is_empty() {
                    format!("{}/", c.id.trim())
                } else {
                    let t = c.prefix.trim();
                    if t.ends_with('/') {
                        t.to_string()
                    } else {
                        format!("{t}/")
                    }
                };
                let id = if c.default_model.contains('/') {
                    c.default_model.trim().to_string()
                } else {
                    format!("{pfx}{}", c.default_model.trim())
                };
                if seen.insert(id.clone()) {
                    out.push(ModelInfo {
                        id,
                        name: format!("{} ({})", c.name, c.default_model.trim()),
                        family: c.id.clone(),
                        speed: "Custom".into(),
                        free: false,
                    });
                }
            }
        }
        for m in models::KNOWN_MODELS {
            if seen.insert(m.id.to_string()) {
                out.push(ModelInfo {
                    id: m.id.to_string(),
                    name: m.name.to_string(),
                    family: m.family.to_string(),
                    speed: m.speed.to_string(),
                    free: m.speed.to_lowercase().contains("free"),
                });
            }
        }
        out
    }
}

pub fn show(
    ui: &mut Ui,
    state: &mut ModelFactoryState,
    current_model: &str,
    custom: &[CustomProvider],
) -> Option<ModelFactoryAction> {
    let mut action = None;

    ui.horizontal(|ui| {
        let live_total: usize = state.live.values().map(|v| v.len()).sum();
        let summary = if state.fetching.is_empty() {
            format!(
                "{} providers ({} custom) · {} curated · {} live loaded",
                models::PROVIDERS.len(),
                custom.len(),
                models::KNOWN_MODELS.len(),
                live_total
            )
        } else {
            format!(
                "Fetching live models from {} provider(s)… · {} live loaded",
                state.fetching.len(),
                live_total
            )
        };
        ui.label(RichText::new(summary).color(theme::dim()).small());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .button("+ Add custom provider")
                .on_hover_text("Add any Coding Plan / PAYG / OpenAI-compatible endpoint")
                .clicked()
            {
                state.adding_custom = true;
                state.custom_draft = CustomDraft::fresh();
            }
            if ui
                .button("Refresh all live")
                .on_hover_text("Fetch fresh /models lists from every configured provider")
                .clicked()
            {
                action = Some(ModelFactoryAction::RefreshAllReady);
            }
        });
    });
    ui.add_space(4.0);

    ui.horizontal(|ui| {
        ui.label(RichText::new("Provider").color(theme::dim()).small());
        crate::ui::text_edit(
            ui,
            &mut state.provider_query,
            crate::ui::TextEditSpec::singleline()
                .hint("deepseek, alibaba, opencode, glm…")
                .width(190.0),
        );
        ui.add_space(10.0);
        ui.label(RichText::new("Model").color(theme::dim()).small());
        crate::ui::text_edit(
            ui,
            &mut state.model_query,
            crate::ui::TextEditSpec::singleline()
                .hint("filter models by name or id…")
                .width(240.0),
        );
    });
    ui.add_space(4.0);

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        for g in GroupFilter::ALL {
            if g == GroupFilter::Custom && custom.is_empty() {
                continue;
            }
            let active = state.group_filter == g;
            if crate::ui::clickable_pill(ui, g.label(), theme::text_secondary(), active).clicked() {
                state.group_filter = g;
            }
        }
    });
    ui.add_space(4.0);
    ui.separator();

    ui.columns(2, |columns| {
        columns[0].visuals_mut().extreme_bg_color = theme::card();
        columns[1].visuals_mut().extreme_bg_color = theme::field();
        // ---- left: organized providers -----------------------------------
        let left = &mut columns[0];
        let q = state.provider_query.trim().to_lowercase();
        let filtered_custom: Vec<&CustomProvider> = custom
            .iter()
            .filter(|c| {
                q.is_empty()
                    || c.name.to_lowercase().contains(&q)
                    || c.id.to_lowercase().contains(&q)
                    || c.base_url.to_lowercase().contains(&q)
            })
            .collect();

        egui::ScrollArea::vertical()
            .id_salt("model-factory-providers")
            .max_height(520.0)
            .auto_shrink([false, false])
            .show(left, |ui| {
                let mut select_builtin: Option<&ProviderSpec> = None;

                if !filtered_custom.is_empty()
                    && matches!(
                        state.group_filter,
                        GroupFilter::All | GroupFilter::Ready | GroupFilter::Custom
                    )
                {
                    ui.small(RichText::new("Custom Providers").color(theme::accent()).strong());
                    for c in &filtered_custom {
                        let selected = !state.adding_custom && state.selected_provider == c.id;
                        let right = if state.fetching.contains(&c.id) {
                            "fetching…".to_string()
                        } else if let Some(list) = state.live.get(&c.id) {
                            format!("{} live", list.len())
                        } else if c.plan.is_empty() {
                            "custom".to_string()
                        } else {
                            c.plan.clone()
                        };
                        let row = row_button(
                            ui,
                            24.0,
                            selected,
                            &format!("{} — {}", c.name, c.base_url),
                            &right,
                        );
                        if row.clicked() {
                            state.adding_custom = false;
                            state.selected_provider = c.id.clone();
                            state.model_query.clear();
                            state.manual.clear();
                            state.sync_setup_fields(&c.id, custom);
                            action = Some(ModelFactoryAction::Refresh(c.id.clone()));
                        }
                    }
                    ui.add_space(6.0);
                }

                let builtins = models::filter_providers(&state.provider_query);

                // In `All` mode (unfiltered query), surface configured remote providers first.
                if state.group_filter == GroupFilter::All && q.is_empty() {
                    let ready: Vec<&ProviderSpec> = builtins
                        .iter()
                        .copied()
                        .filter(|p| {
                            (!p.local && models::is_configured(p))
                                || (p.local && state.live.contains_key(p.id))
                        })
                        .collect();
                    if !ready.is_empty() {
                        ui.small(
                            RichText::new(format!("Ready ({})", ready.len()))
                                .color(theme::ok())
                                .strong(),
                        );
                        for spec in ready {
                            if render_provider_row(ui, state, spec).clicked() {
                                select_builtin = Some(spec);
                            }
                        }
                        ui.add_space(6.0);
                    }
                }

                let groups = match state.group_filter {
                    GroupFilter::All | GroupFilter::Ready | GroupFilter::Free => vec![
                        ProviderGroup::Cloud,
                        ProviderGroup::Direct,
                        ProviderGroup::CodingPlan,
                        ProviderGroup::Local,
                    ],
                    GroupFilter::CodingPlan => vec![ProviderGroup::CodingPlan],
                    GroupFilter::Direct => vec![ProviderGroup::Direct],
                    GroupFilter::Cloud => vec![ProviderGroup::Cloud],
                    GroupFilter::Local => vec![ProviderGroup::Local],
                    GroupFilter::Custom => vec![],
                };

                for grp in groups {
                    let members: Vec<&ProviderSpec> = builtins
                        .iter()
                        .copied()
                        .filter(|p| p.group == grp)
                        .filter(|p| match state.group_filter {
                            GroupFilter::Ready => {
                                (!p.local && models::is_configured(p))
                                    || (p.local && state.live.contains_key(p.id))
                            }
                            GroupFilter::Free => provider_offers_free(state, p),
                            _ => true,
                        })
                        .collect();
                    if members.is_empty() {
                        continue;
                    }
                    ui.small(RichText::new(grp.label()).color(theme::dim()).strong());
                    for spec in members {
                        if render_provider_row(ui, state, spec).clicked() {
                            select_builtin = Some(spec);
                        }
                    }
                    ui.add_space(6.0);
                }

                if let Some(spec) = select_builtin {
                    state.adding_custom = false;
                    state.selected_provider = spec.id.to_string();
                    state.model_query.clear();
                    state.manual.clear();
                    state.sync_setup_fields(spec.id, custom);
                    if spec.live
                        && (spec.local
                            || matches!(spec.id, "openrouter" | "kilocode")
                            || models::is_configured(spec))
                    {
                        action = Some(ModelFactoryAction::Refresh(spec.id.to_string()));
                    }
                }
            });

        // ---- right: setup/plans + live/curated models -------------------
        let right = &mut columns[1];
        if state.adding_custom {
            render_custom_provider_form(right, state, &mut action, false);
            return;
        }

        if let Some(custom_spec) = custom.iter().find(|c| c.id == state.selected_provider) {
            render_custom_provider_right(right, state, custom_spec, current_model, &mut action);
            return;
        }

        let Some(spec) = models::provider(&state.selected_provider) else {
            right.label("Pick a provider on the left or click + Add custom provider.");
            return;
        };

        right.horizontal(|ui| {
            ui.label(RichText::new(spec.name).color(theme::text()).strong().size(15.0));
            let key_label = pool_badge_for_spec(state, spec);
            let configured = !spec.local && models::is_configured(spec);
            ui.label(
                RichText::new(key_label)
                    .color(if spec.local || configured {
                        theme::ok()
                    } else {
                        theme::warn()
                    })
                    .small(),
            );
            if state.live.contains_key(spec.id) {
                ui.label(RichText::new("live").color(theme::ok()).small());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if spec.id == "codex" {
                    if ui.button("ChatGPT accounts…").clicked() {
                        action = Some(ModelFactoryAction::OpenCodexSettings);
                    }
                    return;
                }
                let pool_btn = if !spec.local && !spec.env_keys.is_empty() {
                    "API keys & plan"
                } else {
                    "Key & Plan setup"
                };
                ui.toggle_value(&mut state.show_setup, pool_btn);
                if spec.live {
                    if state.fetching.contains(spec.id) {
                        ui.spinner();
                        ui.label(RichText::new("fetching…").color(theme::dim()).small());
                    } else if ui
                        .button("Fetch live")
                        .on_hover_text("Call this provider's /models endpoint now")
                        .clicked()
                    {
                        action = Some(ModelFactoryAction::Refresh(spec.id.to_string()));
                    }
                }
            });
        });
        right.label(RichText::new(spec.desc).color(theme::dim()).small());
        if !spec.local && !state.show_setup && !state.pool_env.is_empty() {
            if let Some(sum) = state.pool_summaries.get(&state.pool_env).cloned() {
                right.horizontal_wrapped(|ui| {
                    let msg = match sum.active_label.as_deref() {
                        Some(lbl) if sum.total_configured > 1 => format!(
                            "Active account: {lbl} · {}/{} ready ({}x auto-failover)",
                            sum.healthy_count, sum.total_configured, sum.total_configured
                        ),
                        Some(lbl) => format!(
                            "Active account: {lbl} · 1/4 slots filled (add up to 4 for 4x daily quota)"
                        ),
                        None => "No account keys configured yet — click Key Pool (4x) to add up to 4 accounts".into(),
                    };
                    let col = if sum.healthy_count > 1 {
                        theme::ok()
                    } else if sum.healthy_count == 1 {
                        theme::dim()
                    } else {
                        theme::warn()
                    };
                    ui.small(RichText::new(msg).color(col));
                    if sum.total_configured > 1 && ui.small_button("↻ Next key").clicked() {
                        action = Some(ModelFactoryAction::RotateKeyPool {
                            provider_id: spec.id.to_string(),
                            api_key_env: state.pool_env.clone(),
                        });
                    }
                    if sum.healthy_count < sum.total_configured
                        && ui.small_button("Reset limits").clicked()
                    {
                        action = Some(ModelFactoryAction::ClearKeyCooldowns {
                            provider_id: spec.id.to_string(),
                            api_key_env: state.pool_env.clone(),
                        });
                    }
                });
            }
        }

        if let Some(err) = state.errors.get(spec.id) {
            if !state.fetching.contains(spec.id) {
                right.label(RichText::new(err).color(theme::warn()).small());
            }
        }

        // Inline Coding Plan vs PAYG API Plan configuration panel
        if state.show_setup {
            egui::ScrollArea::vertical()
                .id_salt("model-factory-setup-scroll")
                .max_height(345.0)
                .auto_shrink([false, true])
                .show(right, |ui| {
                    render_builtin_plan_setup(ui, state, spec, &mut action);
                });
        }

        right.add_space(4.0);
        let all = state.models(spec.id);
        let mut hits = models::filter_models(&all, &state.model_query);
        hits.retain(|m| match state.cap_filter {
            CapFilter::All => true,
            CapFilter::Free => m.free,
            CapFilter::Vision => models::supports_images(&m.id),
        });
        let live_on = state.live.contains_key(spec.id);
        right.horizontal(|ui| {
            crate::ui::segmented_tabs(
                ui,
                &mut state.cap_filter,
                &[
                    (CapFilter::All, "All"),
                    (CapFilter::Free, "Free"),
                    (CapFilter::Vision, "Vision"),
                ],
            );
            ui.add_space(6.0);
            let count = if live_on {
                format!("{} shown · {} live", hits.len(), all.len())
            } else {
                format!("{} shown · {} curated", hits.len(), all.len())
            };
            ui.label(RichText::new(count).color(theme::dim()).small());
        });

        let list_height = if state.show_setup { 145.0 } else { 420.0 };
        egui::ScrollArea::vertical()
            .id_salt("model-factory-models")
            .max_height(list_height)
            .auto_shrink([false, false])
            .show(right, |ui| {
                if hits.is_empty() {
                    ui.label(
                        RichText::new("No matching models. Enter an id below or adjust filter.")
                            .color(theme::dim())
                            .italics(),
                    );
                }
                for model in &hits {
                    let selected = current_model == model.id;
                    let hint = if selected {
                        "current".to_string()
                    } else if model.free && models::supports_images(&model.id) {
                        "free · vision".to_string()
                    } else if model.free {
                        "free".to_string()
                    } else if models::supports_images(&model.id) {
                        "vision".to_string()
                    } else {
                        String::new()
                    };
                    let row = row_button(
                        ui,
                        24.0,
                        selected,
                        &format!("{}  ·  {}", model.name, model.id),
                        &hint,
                    );
                    if row.clicked() {
                        let chosen = rewrite_for_selected_plan(state, spec, model.clone());
                        action = Some(ModelFactoryAction::Select(chosen));
                    }
                    row.on_hover_text(format!("{}\n{}\n{}", model.name, model.id, model.speed));
                }
            });

        right.add_space(4.0);
        right.separator();
        right.horizontal(|ui| {
            let prefix = if state.setup_prefix.is_empty() {
                spec.prefix
            } else {
                state.setup_prefix.as_str()
            };
            let hint = if prefix.is_empty() {
                "any model id this provider accepts".to_string()
            } else {
                format!("bare id (routed as {prefix})")
            };
            crate::ui::text_edit(
                ui,
                &mut state.manual,
                crate::ui::TextEditSpec::singleline()
                    .hint(&hint)
                    .width(270.0),
            );
            if ui.button("Use id").clicked() && !state.manual.trim().is_empty() {
                let raw = state.manual.trim();
                let id = if prefix.is_empty() || raw.contains('/') {
                    raw.to_string()
                } else {
                    format!("{prefix}{raw}")
                };
                action = Some(ModelFactoryAction::UseManual {
                    provider: spec.id.to_string(),
                    id,
                });
            }
        });
        let shown_endpoint = if !state.setup_base_url.trim().is_empty() {
            state.setup_base_url.trim().to_string()
        } else {
            models::base_url_for(spec)
        };
        right.label(
            RichText::new(format!("Endpoint: {shown_endpoint}"))
                .color(theme::dim())
                .small(),
        );
    });

    ui.add_space(6.0);
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Current").color(theme::dim()).small());
        ui.label(
            RichText::new(format!(
                "{}  ·  {}",
                models::display_name(current_model),
                current_model
            ))
            .color(theme::text())
            .monospace()
            .small(),
        );
    });

    action
}

fn provider_offers_free(state: &ModelFactoryState, spec: &ProviderSpec) -> bool {
    if spec.local {
        return true;
    }
    if matches!(
        spec.id,
        "kilocode"
            | "openrouter"
            | "opencode"
            | "groq"
            | "cerebras"
            | "nvidia"
            | "sambanova"
            | "google"
            | "huggingface"
            | "mistral"
    ) {
        return true;
    }
    state
        .live
        .get(spec.id)
        .is_some_and(|list| list.iter().any(|m| m.free))
        || models::models_for(spec.id).iter().any(|m| m.free)
}

fn pool_badge_for_spec(state: &ModelFactoryState, spec: &ProviderSpec) -> String {
    if spec.id == "codex" {
        return models::key_status_label(spec);
    }
    if spec.local {
        return "local server".to_string();
    }
    if spec.env_keys.is_empty() {
        return "no key needed".to_string();
    }
    for env_name in spec.env_keys {
        if let Some(sum) = state.pool_summaries.get(*env_name) {
            if sum.total_configured > 0 {
                return if sum.total_configured > 1 {
                    if sum.healthy_count == sum.total_configured {
                        format!(
                            "{}/{} keys · {}x",
                            sum.healthy_count, sum.total_configured, sum.total_configured
                        )
                    } else {
                        format!("{}/{} ready", sum.healthy_count, sum.total_configured)
                    }
                } else if sum.healthy_count == 1 {
                    "1 key ready".to_string()
                } else {
                    "0/1 (limit hit)".to_string()
                };
            }
        }
    }
    models::key_status(spec).to_string()
}

fn render_provider_row(
    ui: &mut Ui,
    state: &ModelFactoryState,
    spec: &ProviderSpec,
) -> egui::Response {
    let selected = !state.adding_custom && state.selected_provider == spec.id;
    let pool_badge = pool_badge_for_spec(state, spec);
    let right = if state.fetching.contains(spec.id) {
        "fetching…".to_string()
    } else if let Some(list) = state.live.get(spec.id) {
        if pool_badge.contains("x") || pool_badge.contains('/') {
            format!("{pool_badge} · {} live", list.len())
        } else {
            format!("{} live", list.len())
        }
    } else if state.errors.contains_key(spec.id) && !spec.local {
        "error".to_string()
    } else {
        pool_badge
    };
    let row = row_button(
        ui,
        24.0,
        selected,
        &format!("{} — {}", spec.name, spec.desc),
        &right,
    );
    let hover = format!("{} — {}", spec.name, spec.desc);
    row.on_hover_text(hover)
}

fn format_cooldown_remaining(secs: u64) -> String {
    if secs >= 3600 {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        format!("{h}h{m:02}m")
    } else if secs >= 60 {
        format!("{}m", secs / 60)
    } else {
        format!("{secs}s")
    }
}

fn collect_slot_edits(slots: &[KeySlotDraft]) -> Vec<KeySlotEdit> {
    slots
        .iter()
        .map(|s| KeySlotEdit {
            label: s.label.clone(),
            replacement_key: if s.new_key.trim().is_empty() {
                None
            } else {
                Some(s.new_key.trim().to_string())
            },
            clear: s.clear_saved && s.new_key.trim().is_empty(),
            enabled: s.enabled,
        })
        .collect()
}

fn render_key_pool_section(
    ui: &mut Ui,
    state: &mut ModelFactoryState,
    provider_id: &str,
    key_env: &str,
    plans: &[ProviderPlan],
    action: &mut Option<ModelFactoryAction>,
) {
    if state.pool_env != key_env {
        state.load_pool_for_env(key_env);
    }
    let summary = state.pool_summaries.get(key_env).cloned();
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!("Account Key Pool ({key_env})"))
                .color(theme::text())
                .strong()
                .small(),
        );
        if let Some(ref s) = summary {
            let badge = if s.total_configured > 1 {
                format!("{}/{} healthy · {}x quota", s.healthy_count, s.total_configured, s.total_configured)
            } else if s.total_configured == 1 {
                "1 configured · add up to 4".to_string()
            } else {
                "0 configured".to_string()
            };
            ui.label(
                RichText::new(badge)
                    .color(if s.healthy_count > 1 {
                        theme::ok()
                    } else if s.healthy_count == 1 {
                        theme::accent()
                    } else {
                        theme::dim()
                    })
                    .small(),
            );
            if s.total_configured > 1 && ui.small_button("↻ Rotate").clicked() {
                *action = Some(ModelFactoryAction::RotateKeyPool {
                    provider_id: provider_id.to_string(),
                    api_key_env: key_env.to_string(),
                });
            }
            if s.healthy_count < s.total_configured && ui.small_button("Reset limits").clicked() {
                *action = Some(ModelFactoryAction::ClearKeyCooldowns {
                    provider_id: provider_id.to_string(),
                    api_key_env: key_env.to_string(),
                });
            }
        }
        if ui.small_button("+ Add account").clicked() {
            let idx = state.pool_slots.len();
            state.pool_slots.push(KeySlotDraft {
                label: format!("Account #{}", idx + 1),
                new_key: String::new(),
                clear_saved: false,
                has_saved: false,
                masked_saved: String::new(),
                enabled: true,
                status: SlotStatusKind::Empty,
            });
        }
    });
    ui.small(
        RichText::new("Auto-switches to the next healthy account on 429 daily limits / 402 credits / key errors. Paste one per account or comma-separated keys.")
            .color(theme::dim()),
    );
    ui.add_space(3.0);

    let first_before = state
        .pool_slots
        .first()
        .map(|s| s.new_key.clone())
        .unwrap_or_default();

    for slot in &mut state.pool_slots {
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut slot.enabled, "Enabled");
                ui.label("Account label");
                crate::ui::text_edit(
                    ui, &mut slot.label,
                    crate::ui::TextEditSpec::singleline().hint("Account label").width(130.0),
                );
                let (status, color) = if slot.clear_saved {
                    ("Clearing on save".to_owned(), theme::warn())
                } else if !slot.new_key.trim().is_empty() {
                    ("Pending save".to_owned(), theme::accent())
                } else {
                    match &slot.status {
                        SlotStatusKind::Active => ("Active".to_owned(), theme::ok()),
                        SlotStatusKind::Standby => ("Standby".to_owned(), theme::text_secondary()),
                        SlotStatusKind::Cooldown { remaining_secs, daily, .. } => {
                            let kind = if *daily { "Daily limit" } else { "Rate limit" };
                            (format!("{kind} · {}", format_cooldown_remaining(*remaining_secs)), theme::warn())
                        }
                        SlotStatusKind::Disabled => ("Disabled".to_owned(), theme::dim()),
                        SlotStatusKind::Empty => ("No key saved".to_owned(), theme::dim()),
                    }
                };
                ui.label(RichText::new(status).color(color).small());
            });
            ui.label(RichText::new("API key").color(theme::text()).strong());
            ui.scope(|ui| {
                let visuals = &mut ui.style_mut().visuals;
                visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, theme::border_strong());
                let hint = if slot.has_saved && !slot.clear_saved {
                    format!("Saved ({}) · paste to replace", slot.masked_saved)
                } else {
                    "Paste API key".to_owned()
                };
                crate::ui::text_edit(
                    ui, &mut slot.new_key,
                    crate::ui::TextEditSpec::singleline().password(true).hint(&hint)
                        .width((ui.available_width() - 12.0).max(20.0)),
                );
            });
            if !slot.new_key.is_empty() {
                slot.clear_saved = false;
            }
            if ((slot.has_saved && !slot.clear_saved) || !slot.new_key.is_empty())
                && ui.small_button("Clear key").clicked() {
                slot.new_key.clear();
                if slot.has_saved {
                    slot.clear_saved = true;
                }
            }
        });
    }

    if let Some(first_after) = state.pool_slots.first().map(|s| s.new_key.as_str()) {
        if first_after != first_before {
            if let Some(inferred_id) = models::infer_plan_for_key(provider_id, first_after) {
                if let Some(p) = plans.iter().find(|p| p.id == inferred_id) {
                    state.setup_plan_id = p.id.to_string();
                    state.setup_base_url = p.base_url.to_string();
                    state.setup_prefix = p.prefix.to_string();
                }
            }
        }
    }
}

fn render_builtin_plan_setup(
    ui: &mut Ui,
    state: &mut ModelFactoryState,
    spec: &ProviderSpec,
    action: &mut Option<ModelFactoryAction>,
) {
    let plans = models::plans_for(spec.id);
    egui::Frame::none()
        .fill(theme::card())
        .rounding(egui::Rounding::same(6.0))
        .inner_margin(egui::Margin::same(8.0))
        .show(ui, |ui| {
            let mut active_plan: Option<ProviderPlan> = plans
                .iter()
                .copied()
                .find(|p| p.id == state.setup_plan_id)
                .or_else(|| plans.first().copied());

            if plans.len() > 1 {
                ui.small(RichText::new("Plan (auto-selects endpoint & routing):").color(theme::dim()));
                ui.horizontal_wrapped(|ui| {
                    for p in &plans {
                        let is_sel = state.setup_plan_id == p.id;
                        if ui.selectable_label(is_sel, p.label).clicked() {
                            state.setup_plan_id = p.id.to_string();
                            let saved = if p.base_url_env.is_empty() {
                                None
                            } else {
                                load_api_key_named(p.base_url_env)
                            };
                            state.setup_base_url = saved
                                .filter(|u| u.starts_with("http"))
                                .unwrap_or_else(|| p.base_url.to_string());
                            state.setup_prefix = p.prefix.to_string();
                            if !p.api_key_env.is_empty() {
                                state.load_pool_for_env(p.api_key_env);
                            }
                            active_plan = Some(*p);
                        }
                    }
                });
                if let Some(p) = active_plan {
                    ui.small(RichText::new(p.desc).color(theme::dim()));
                }
            }

            let key_env = active_plan
                .map(|p| p.api_key_env)
                .or_else(|| spec.env_keys.first().copied())
                .unwrap_or("");
            let base_env = active_plan
                .map(|p| p.base_url_env)
                .or_else(|| spec.base_url_env.first().copied())
                .unwrap_or("");

            if !spec.local && !key_env.is_empty() {
                render_key_pool_section(ui, state, spec.id, key_env, &plans, action);
                ui.add_space(4.0);
            }

            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Endpoint URL").small());
                crate::ui::text_edit(
                    ui,
                    &mut state.setup_base_url,
                    crate::ui::TextEditSpec::singleline()
                        .hint("https://.../v1")
                        .width(260.0),
                );
                if let Some(p) = active_plan {
                    if ui.small_button("Reset URL").clicked() {
                        state.setup_base_url = p.base_url.to_string();
                    }
                }
            });

            ui.horizontal(|ui| {
                let save_lbl = if !spec.local && !key_env.is_empty() {
                    "Save Key Pool & Plan + Fetch Live"
                } else {
                    "Save Plan & Fetch Live"
                };
                if ui.button(save_lbl).clicked() {
                    if !spec.local && !key_env.is_empty() {
                        *action = Some(ModelFactoryAction::SaveKeyPool {
                            provider_id: spec.id.to_string(),
                            api_key_env: key_env.to_string(),
                            base_url: state.setup_base_url.trim().to_string(),
                            base_url_env: base_env.to_string(),
                            slots: collect_slot_edits(&state.pool_slots),
                        });
                    } else {
                        *action = Some(ModelFactoryAction::SaveProviderPlan {
                            provider_id: spec.id.to_string(),
                            api_key: String::new(),
                            base_url: state.setup_base_url.trim().to_string(),
                            api_key_env: String::new(),
                            base_url_env: base_env.to_string(),
                        });
                    }
                }
                if spec.local {
                    ui.small(RichText::new("No API key required for local server.").color(theme::dim()));
                }
            });
        });
}

fn rewrite_for_selected_plan(
    state: &ModelFactoryState,
    spec: &ProviderSpec,
    mut model: ModelInfo,
) -> ModelInfo {
    if spec.id == "zhipu" && state.setup_plan_id == "zhipu-coding" && !model.id.starts_with("zhipu-coding/") {
        let bare = model.id.strip_prefix("zhipu/").unwrap_or(&model.id);
        model.id = format!("zhipu-coding/{bare}");
    } else if spec.id == "kimi" && state.setup_plan_id == "kimi-coding" && !model.id.starts_with("kimi-coding/") {
        let bare = model.id.strip_prefix("kimi/").unwrap_or(&model.id);
        model.id = format!("kimi-coding/{bare}");
    } else if (spec.id == "opencode" || spec.id == "opencode-go")
        && state.setup_plan_id == "opencode-go"
        && !model.id.starts_with("go-anthropic/")
        && !model.id.starts_with("opencode-go/")
    {
        let bare = model.id.strip_prefix("opencode/").unwrap_or(&model.id);
        model.id = format!("opencode-go/{bare}");
    }
    model
}

fn render_custom_provider_form(
    ui: &mut Ui,
    state: &mut ModelFactoryState,
    action: &mut Option<ModelFactoryAction>,
    editing_existing: bool,
) {
    ui.label(
        RichText::new(if editing_existing {
            "Edit Custom Provider"
        } else {
            "Add Custom OpenAI-Compatible Provider"
        })
        .color(theme::accent())
        .strong()
        .size(15.0),
    );
    ui.small(RichText::new("Works with any Coding Plan proxy, vLLM gateway, or OpenAI-compatible API.").color(theme::dim()));
    ui.add_space(6.0);

    ui.horizontal(|ui| {
        ui.label("Plan");
        ui.selectable_value(&mut state.custom_draft.plan, "Coding Plan".into(), "Coding Plan");
        ui.selectable_value(&mut state.custom_draft.plan, "PAYG API".into(), "PAYG API Plan");
        ui.selectable_value(&mut state.custom_draft.plan, "Local / Proxy".into(), "Local / Proxy");
    });
    ui.horizontal(|ui| {
        ui.label("Display name");
        crate::ui::text_edit(
            ui,
            &mut state.custom_draft.name,
            crate::ui::TextEditSpec::singleline()
                .hint("e.g. My Coding Gateway")
                .width(240.0),
        );
    });
    ui.horizontal(|ui| {
        ui.label("Provider ID");
        let resp = crate::ui::text_edit(
            ui,
            &mut state.custom_draft.id,
            crate::ui::TextEditSpec::singleline()
                .hint("e.g. my-gateway (letters/digits/-)")
                .width(220.0),
        );
        if resp.changed() && !editing_existing {
            let clean = slug_id(&state.custom_draft.id);
            if !clean.is_empty() {
                state.custom_draft.prefix = format!("{clean}/");
                if state.custom_draft.api_key_env.is_empty() {
                    state.custom_draft.api_key_env =
                        format!("{}_API_KEY", clean.to_uppercase().replace('-', "_"));
                }
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("Endpoint URL");
        crate::ui::text_edit(
            ui,
            &mut state.custom_draft.base_url,
            crate::ui::TextEditSpec::singleline()
                .hint("https://api.example.com/v1")
                .width(280.0),
        );
    });
    ui.horizontal(|ui| {
        ui.label("Routing prefix");
        crate::ui::text_edit(
            ui,
            &mut state.custom_draft.prefix,
            crate::ui::TextEditSpec::singleline()
                .hint("my-gateway/")
                .width(160.0),
        );
        ui.label("Env key name");
        crate::ui::text_edit(
            ui,
            &mut state.custom_draft.api_key_env,
            crate::ui::TextEditSpec::singleline()
                .hint("MY_GATEWAY_API_KEY")
                .width(170.0),
        );
    });
    ui.horizontal(|ui| {
        ui.label("API Key");
        crate::ui::text_edit(
            ui,
            &mut state.custom_draft.api_key,
            crate::ui::TextEditSpec::singleline()
                .password(true)
                .hint("saved in ~/.aura/keys.json (optional for local)")
                .width(280.0),
        );
    });
    ui.horizontal(|ui| {
        ui.label("Default model");
        crate::ui::text_edit(
            ui,
            &mut state.custom_draft.default_model,
            crate::ui::TextEditSpec::singleline()
                .hint("optional starter model id")
                .width(240.0),
        );
    });
    ui.add_space(6.0);
    let can_save = !slug_id(&state.custom_draft.id).is_empty()
        && state.custom_draft.base_url.trim().starts_with("http");
    ui.horizontal(|ui| {
        if ui
            .add_enabled(can_save, egui::Button::new("Save & Fetch Live Models"))
            .clicked()
        {
            let id = slug_id(&state.custom_draft.id);
            let name = if state.custom_draft.name.trim().is_empty() {
                id.clone()
            } else {
                state.custom_draft.name.trim().to_string()
            };
            let prefix = if state.custom_draft.prefix.trim().is_empty() {
                format!("{id}/")
            } else {
                let p = state.custom_draft.prefix.trim();
                if p.ends_with('/') {
                    p.to_string()
                } else {
                    format!("{p}/")
                }
            };
            *action = Some(ModelFactoryAction::SaveCustomProvider {
                provider: CustomProvider {
                    id,
                    name,
                    plan: state.custom_draft.plan.clone(),
                    base_url: state
                        .custom_draft
                        .base_url
                        .trim()
                        .trim_end_matches('/')
                        .to_string(),
                    api_key_env: state.custom_draft.api_key_env.trim().to_string(),
                    prefix,
                    default_model: state.custom_draft.default_model.trim().to_string(),
                },
                api_key: state.custom_draft.api_key.trim().to_string(),
            });
            state.adding_custom = false;
        }
        if ui.button("Cancel").clicked() {
            state.adding_custom = false;
        }
    });
}

fn render_custom_provider_right(
    ui: &mut Ui,
    state: &mut ModelFactoryState,
    custom: &CustomProvider,
    current_model: &str,
    action: &mut Option<ModelFactoryAction>,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(&custom.name).color(theme::text()).strong().size(15.0));
        if !custom.plan.is_empty() {
            ui.label(RichText::new(&custom.plan).color(theme::accent()).small());
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Delete").clicked() {
                *action = Some(ModelFactoryAction::DeleteCustomProvider(custom.id.clone()));
            }
            if !custom.api_key_env.trim().is_empty() {
                ui.toggle_value(&mut state.custom_show_pool, "Key Pool (4x)");
            }
            if state.fetching.contains(&custom.id) {
                ui.spinner();
            } else if ui.button("Fetch live").clicked() {
                *action = Some(ModelFactoryAction::Refresh(custom.id.clone()));
            }
        });
    });
    ui.small(
        RichText::new(format!("{} · env: {}", custom.base_url, custom.api_key_env))
            .color(theme::dim()),
    );
    if state.custom_show_pool && !custom.api_key_env.trim().is_empty() {
        let env_name = custom.api_key_env.trim().to_string();
        egui::Frame::none()
            .fill(theme::card())
            .rounding(egui::Rounding::same(6.0))
            .inner_margin(egui::Margin::same(8.0))
            .show(ui, |ui| {
                render_key_pool_section(ui, state, &custom.id, &env_name, &[], action);
                if ui.button("Save Key Pool & Fetch Live").clicked() {
                    *action = Some(ModelFactoryAction::SaveKeyPool {
                        provider_id: custom.id.clone(),
                        api_key_env: env_name.clone(),
                        base_url: custom.base_url.clone(),
                        base_url_env: String::new(),
                        slots: collect_slot_edits(&state.pool_slots),
                    });
                }
            });
    }
    if let Some(err) = state.errors.get(&custom.id) {
        ui.small(RichText::new(err).color(theme::warn()));
    }
    ui.separator();

    let all = state.live.get(&custom.id).cloned().unwrap_or_default();
    let hits = models::filter_models(&all, &state.model_query);
    egui::ScrollArea::vertical()
        .id_salt("model-factory-custom-models")
        .max_height(260.0)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if hits.is_empty() && !custom.default_model.trim().is_empty() {
                let pfx = if custom.prefix.is_empty() {
                    format!("{}/", custom.id)
                } else {
                    custom.prefix.clone()
                };
                let full_id = if custom.default_model.contains('/') {
                    custom.default_model.clone()
                } else {
                    format!("{pfx}{}", custom.default_model)
                };
                let row = row_button(ui, 24.0, current_model == full_id, &full_id, "default");
                if row.clicked() {
                    *action = Some(ModelFactoryAction::Select(ModelInfo {
                        id: full_id,
                        name: custom.default_model.clone(),
                        family: custom.id.clone(),
                        speed: "Custom".into(),
                        free: false,
                    }));
                }
            }
            for model in &hits {
                let selected = current_model == model.id;
                let row = row_button(
                    ui,
                    24.0,
                    selected,
                    &format!("{}  ·  {}", model.name, model.id),
                    if selected { "current" } else { "live" },
                );
                if row.clicked() {
                    *action = Some(ModelFactoryAction::Select(model.clone()));
                }
            }
        });

    ui.separator();
    ui.horizontal(|ui| {
        let hint = format!("bare id (prefixed with {})", custom.prefix);
        crate::ui::text_edit(
            ui,
            &mut state.manual,
            crate::ui::TextEditSpec::singleline()
                .hint(&hint)
                .width(260.0),
        );
        if ui.button("Use id").clicked() && !state.manual.trim().is_empty() {
            let raw = state.manual.trim();
            let id = if custom.prefix.is_empty() || raw.starts_with(&custom.prefix) {
                raw.to_string()
            } else {
                format!("{}{raw}", custom.prefix)
            };
            *action = Some(ModelFactoryAction::UseManual {
                provider: custom.id.clone(),
                id,
            });
        }
    });
}

fn slug_id(raw: &str) -> String {
    raw.trim()
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_pools_view_targets_kilocode_with_four_account_slots() {
        let mut st = ModelFactoryState::default();
        st.open_free_pools(&[]);
        assert!(st.open);
        assert!(st.show_setup);
        assert_eq!(st.group_filter, GroupFilter::Free);
        assert_eq!(st.selected_provider, "kilocode");
        assert_eq!(st.pool_env, "KILOCODE_API_KEY");
        assert_eq!(st.pool_slots.len(), 4);
        assert_eq!(st.pool_slots[0].label, "milodule3@gmail.com");
        assert_eq!(st.pool_slots[1].label, "leanproiq@gmail.com");
        assert_eq!(st.pool_slots[2].label, "miryana963@gmail.com");
        assert_eq!(st.pool_slots[3].label, "dukezr78@gmail.com");

        st.pool_slots[1].new_key = "kilo-second-key".into();
        let edits = collect_slot_edits(&st.pool_slots);
        assert_eq!(edits[1].replacement_key.as_deref(), Some("kilo-second-key"));
        assert!(!edits[1].clear);
    }
}
