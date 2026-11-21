//! The desktop-only /pet capability. User answers and lifecycle remain in the chat kernel.
use std::{collections::BTreeMap, path::PathBuf, sync::Arc, time::Duration};

use deepagent_app_core::{
    attachment_service::FileAttachmentResolver,
    canvas_artifact_service::CanvasArtifactService,
    canvas_model_gateway::{CanvasImageRequest, CanvasModelBridge, CanvasVideoRequest},
    runtime_service::RuntimeService,
};
use deepagent_core::{
    error::{CoreError, Result},
    message::MessageAttachment,
};
use deepagent_tools::{
    Permission, PermissionSet, RiskLevel, Tool, ToolDescriptor, ToolExecutionContext, ToolOutput,
};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::Mutex;

use crate::{
    pet_creation::{self, SourceOptions},
    pet_store::{CustomManifest, PetStore},
};

pub(crate) struct PetWorkflow {
    root: PathBuf,
    runtime: Arc<RuntimeService>,
    gateway: Arc<dyn CanvasModelBridge>,
    artifacts: Arc<CanvasArtifactService>,
    upload: Option<MessageAttachment>,
    work: Mutex<Work>,
}

#[derive(Default)]
struct Work {
    generated_reference: Option<String>,
    motions: BTreeMap<Motion, String>,
}

#[derive(Clone, Copy, Ord, PartialOrd, Eq, PartialEq, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Motion {
    Idle,
    Run,
    Nap,
}

impl Motion {
    fn instruction(self) -> &'static str {
        match self {
            Self::Idle => "Front-facing idle with subtle breathing and a seamless standing loop.",
            Self::Run => {
                "A seamless run cycle in place facing screen left throughout. Do not travel."
            }
            Self::Nap => {
                "Resting in place with closed eyes and slow breathing, a seamless nap loop."
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Status,
    Reference {
        appearance: String,
    },
    Motion {
        action: Motion,
        description: String,
        #[serde(default)]
        retry: bool,
    },
    Preview {
        name: String,
        #[serde(default)]
        include_nap: bool,
    },
}

impl PetWorkflow {
    pub(crate) fn new(
        root: PathBuf,
        runtime: Arc<RuntimeService>,
        gateway: Arc<dyn CanvasModelBridge>,
        artifacts: Arc<CanvasArtifactService>,
        upload: Option<MessageAttachment>,
    ) -> Self {
        Self {
            root,
            runtime,
            gateway,
            artifacts,
            upload,
            work: Mutex::default(),
        }
    }

    async fn execute(&self, action: Action, context: &ToolExecutionContext) -> Result<Value> {
        let mut work = self.work.lock().await;
        let ffmpeg = self
            .runtime
            .installed_executable("ffmpeg")
            .filter(|path| path.is_file());
        if matches!(&action, Action::Status) {
            return Ok(
                json!({"has_reference": self.upload.is_some() || work.generated_reference.is_some(),
                "uploaded_reference": self.upload.is_some(), "completed_actions": work.motions.keys().collect::<Vec<_>>(),
                "ffmpeg_ready": ffmpeg.is_some(), "ffmpeg_setup": "Settings → On-demand resources → FFmpeg"}),
            );
        }
        let ffmpeg =
            ffmpeg.ok_or_else(|| CoreError::invalid("请先在设置 → 按需下载资源中安装 FFmpeg"))?;
        match action {
            Action::Status => unreachable!(),
            Action::Reference { appearance } => {
                if self.upload.is_some() || work.generated_reference.is_some() {
                    return Ok(json!({"reference_ready": true, "reused": true}));
                }
                let appearance = text(&appearance)?;
                let output = self.gateway.generate_image(CanvasImageRequest {
                    prompt: format!("{appearance}\nOne full-body desktop pet, centered, head and feet visible, neutral pose, pure solid green (#00FF00) background, no shadows, lettering or scenery."),
                    operation: "image_generate".into(), ..Default::default()
                }).await?;
                work.generated_reference = Some(output.artifact_uri);
                Ok(json!({"reference_ready": true}))
            }
            Action::Motion {
                action,
                description,
                retry,
            } => {
                if work.motions.contains_key(&action) && !retry {
                    return Ok(json!({"action": action, "ready": true, "reused": true}));
                }
                let description = text(&description)?;
                let reference = match &self.upload {
                    Some(upload) => {
                        let upload = upload.clone();
                        tokio::task::spawn_blocking(move || {
                            FileAttachmentResolver::verified_image_data_url(&upload)
                        })
                        .await
                        .map_err(|err| CoreError::other(err.to_string()))??
                        .ok_or_else(|| CoreError::invalid("请重新上传参考图"))?
                    }
                    None => work
                        .generated_reference
                        .clone()
                        .ok_or_else(|| CoreError::invalid("请先生成角色参考图"))?,
                };
                let output = self.gateway.generate_video(CanvasVideoRequest {
                    prompt: format!("{} {description}\nKeep the reference character's design, full body, fixed camera, fixed scale and floor line. Use a completely solid green (#00FF00) background, with no shadows, text or scenery.", action.instruction()),
                    image_url: Some(reference), timeout_ms: VIDEO_TIMEOUT_MS, cancel: Some(context.cancel_flag()), ..Default::default()
                }).await?;
                work.motions.insert(action, output.artifact_uri);
                Ok(json!({"action": action, "ready": true}))
            }
            Action::Preview { name, include_nap } => {
                CustomManifest::validate_name(name.trim()).map_err(CoreError::invalid)?;
                let path = |motion: Motion| {
                    let reference = work.motions.get(&motion).ok_or_else(|| {
                        CoreError::invalid(format!("Missing motion: {}", motion.instruction()))
                    })?;
                    self.artifacts.video_file_path(reference, None)
                };
                let idle = path(Motion::Idle)?;
                let run = path(Motion::Run)?;
                let nap = include_nap.then(|| path(Motion::Nap)).transpose()?;
                let root = self.root.clone();
                let ctx = context.clone();
                let name_for_worker = name.clone();
                let preview = tokio::task::spawn_blocking(move || {
                    let preview = pet_creation::prepare(
                        &root,
                        &ffmpeg,
                        &name_for_worker,
                        &idle,
                        &run,
                        nap.as_deref(),
                        SourceOptions {
                            green_screen: true,
                            flip_run: false,
                        },
                    )?;
                    if ctx.is_cancelled() {
                        PetStore::new(root, PathBuf::new()).discard_preview(&preview.id)?;
                        return Err("桌宠制作已取消".to_string());
                    }
                    Ok(preview)
                })
                .await
                .map_err(|err| CoreError::other(err.to_string()))?
                .map_err(CoreError::other)?;
                Ok(json!({"pet_preview_id": preview.id, "name": name.trim(), "nap": include_nap}))
            }
        }
    }
}

const VIDEO_TIMEOUT_MS: u64 = 600_000;

fn text(value: &str) -> Result<&str> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 4000 {
        return Err(CoreError::invalid("桌宠描述必须为 1–4000 字"));
    }
    Ok(value)
}

#[async_trait::async_trait]
impl Tool for PetWorkflow {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "pet_create".into(),
            description: "Create a desktop pet in the current /pet turn. status: check the runtime and existing media; reference: provide appearance only when there is no uploaded image; motion: provide action and description; preview: provide the pet name and whether to include nap. A preview is not installed until the user clicks Install.".into(),
            parameters: json!({"type":"object", "additionalProperties":false, "required":["operation"], "properties":{
                "operation":{"type":"string","enum":["status","reference","motion","preview"]},
                "appearance":{"type":"string"}, "action":{"type":"string","enum":["idle","run","nap"]},
                "description":{"type":"string"}, "retry":{"type":"boolean"}, "name":{"type":"string"}, "include_nap":{"type":"boolean"}
            }}),
            risk: RiskLevel::Medium,
            required_permissions: PermissionSet::from_iter_perms([Permission::Network, Permission::WorkspaceWrite]),
        }
    }

    async fn invoke(&self, args: Value) -> Result<ToolOutput> {
        self.invoke_with_context(args, ToolExecutionContext::default())
            .await
    }

    fn bounded_by_run_timeout(&self) -> bool {
        false
    }

    async fn invoke_with_context(
        &self,
        args: Value,
        context: ToolExecutionContext,
    ) -> Result<ToolOutput> {
        let context = context.child();
        let action: Action =
            serde_json::from_value(args).map_err(|err| CoreError::invalid(err.to_string()))?;
        let deadline = match action {
            Action::Motion { .. } => Duration::from_millis(VIDEO_TIMEOUT_MS + 30_000),
            _ => ToolExecutionContext::DEFAULT_TIMEOUT,
        };
        let work = tokio::time::timeout(deadline, self.execute(action, &context));
        let result = tokio::select! {
            biased;
            _ = context.cancelled() => Err(CoreError::other("桌宠制作已取消")),
            result = work => result.unwrap_or_else(|_| Err(CoreError::other("桌宠制作步骤超时"))),
        };
        if result.is_err() {
            context
                .cancel_flag()
                .store(true, std::sync::atomic::Ordering::Release);
        }
        Ok(result.map_or_else(
            |err| ToolOutput::failure(err.to_string()),
            ToolOutput::success,
        ))
    }
}
