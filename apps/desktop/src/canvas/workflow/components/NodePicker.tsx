import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useCanvasStore } from "../store/canvasStore";
import { useCreativeStore } from "../store/creativeStore";
import { useProfessionalStore } from "../store/professionalStore";
import {
  CREATIVE_NODE_PICKER_CATEGORIES,
  PROFESSIONAL_NODE_PICKER_TABS,
  type CreativePickerCategory,
  type CreativeNodeKind,
  type ProfessionalNodeKind,
} from "../types";
import { PickerIcon } from "./PickerIcon";
import { SnippetsTab } from "./SnippetsTab";
import { importCanvasMediaFile, type CanvasMediaKind } from "../utils/canvasMedia";

const ICON_COLOR = "var(--wf-muted)";

const CREATIVE_PICKER_GROUPS = [
  { key: "basic", keys: ["text", "image", "video", "camera", "director", "compare", "template", "character"] },
  { key: "media", keys: ["audio", "storyboard"] },
  { key: "resources", keys: ["upload"] },
] as const;

export function NodePicker() {
  const { t } = useTranslation();
  const mode = useCanvasStore((s) => s.mode);
  const nodePicker = useCanvasStore((s) => s.nodePicker);
  const pickerWiring = useCanvasStore((s) => s.pickerWiring);
  const closeNodePicker = useCanvasStore((s) => s.closeNodePicker);
  const addCreativeNode = useCreativeStore((s) => s.addNode);
  const addProfessionalNode = useProfessionalStore((s) => s.addNode);
  const panelRef = useRef<HTMLDivElement | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const [uploadAccept, setUploadAccept] = useState("image/*,video/*,audio/*");
  const [uploadContext, setUploadContext] = useState<{
    category: string;
    action: string;
    actionKey: string;
  } | null>(null);
  const [activeTab, setActiveTab] = useState(0);

  useEffect(() => {
    if (!nodePicker) {
      setUploadContext(null);
      setActiveTab(0);
    }
  }, [nodePicker]);

  useLayoutEffect(() => {
    const el = panelRef.current;
    if (!el || !nodePicker) return;
    const { offsetWidth: width, offsetHeight: height } = el;
    const margin = 8;
    el.style.left = `${Math.max(margin, Math.min(nodePicker.x, window.innerWidth - width - margin))}px`;
    el.style.top = `${Math.max(margin, Math.min(nodePicker.y, window.innerHeight - height - margin))}px`;
  }, [nodePicker, activeTab, t]);

  /** 新节点建好后按接线意图批量连线；框选批量接入与单点拖出走同一条链路。 */
  const wireNewNode = (newNodeId: string) => {
    if (!pickerWiring) return;
    const connections = [
      ...pickerWiring.sources.map((source) => ({ source, target: newNodeId })),
      ...pickerWiring.targets.map((target) => ({ source: newNodeId, target })),
    ];
    if (!connections.length) return;
    const store = mode === "creative" ? useCreativeStore.getState() : useProfessionalStore.getState();
    store.connectMany(connections);
  };

  const createCreativeNode = (kind: CreativeNodeKind, extraData: Record<string, unknown> = {}) => {
    if (!nodePicker) return;
    const newNodeId = addCreativeNode(kind, nodePicker.worldX, nodePicker.worldY);
    if (Object.keys(extraData).length > 0) useCreativeStore.getState().updateNodeData(newNodeId, extraData);
    wireNewNode(newNodeId);
    closeNodePicker();
  };

  const createCategoryNode = (category: CreativePickerCategory) => {
    if (!nodePicker) return;
    const label = t(`canvas.picker.categories.${category.key}`);
    const newNodeId = useCreativeStore.getState().addNodeAt("category-picker", nodePicker.worldX, nodePicker.worldY, {
      label,
      creativeCategory: label,
      creativeCategoryKey: category.key,
      creativeAction: t("canvas.picker.chooseType"),
      creativeActionKey: "category-picker",
    });
    wireNewNode(newNodeId);
    closeNodePicker();
  };

  const openUpload = (accept: string, context: { category: string; action: string; actionKey: string }) => {
    setUploadAccept(accept);
    setUploadContext(context);
    if (fileInputRef.current) {
      fileInputRef.current.value = "";
      fileInputRef.current.click();
    }
  };

  const handleFiles = async (files: FileList | null) => {
    if (!nodePicker || !files || files.length === 0) return;
    const context = uploadContext ?? { category: t("canvas.picker.categories.upload"), action: t("canvas.picker.localFile"), actionKey: "upload" };
    let connected = false;
    for (const [index, file] of Array.from(files).entries()) {
      const mime = file.type || "";
      const mediaKind: CanvasMediaKind =
        context.actionKey === "parse-document"
          ? "document"
          : mime.startsWith("video/")
            ? "video"
            : mime.startsWith("audio/")
              ? "audio"
              : "image";
      const kind: CreativeNodeKind =
        mediaKind === "document"
          ? "text-gen"
          : mediaKind === "video"
            ? "video-gen"
            : mediaKind === "audio"
              ? "audio"
              : "image-gen";
      let reference: string;
      try {
        // data URL 只是 webview 到内核的一次性载体，节点上只留 artifact 引用。
        reference = await importCanvasMediaFile(mediaKind, file);
      } catch (error) {
        console.error(`[canvas] ${file.name} 入库失败，已跳过:`, error);
        continue;
      }
      const extraData: Record<string, unknown> = {
        label: file.name.replace(/\.[^.]+$/, "") || file.name,
        creativeCategory: context.category,
        creativeAction: context.action,
        creativeActionKey: context.actionKey,
        sourceFileName: file.name,
        mediaUrl: reference,
        mediaType: mediaKind,
      };
      if (mediaKind === "video") extraData.videoUrl = reference;
      if (mediaKind === "audio") extraData.audioReference = reference;
      if (mediaKind === "image") extraData.imageUrl = reference;
      if (kind === "text-gen") extraData.prompt = t("canvas.picker.documentToParse", { name: file.name });
      const newNodeId = useCreativeStore.getState().addNode(kind, nodePicker.worldX + index * 264, nodePicker.worldY + index * 24);
      useCreativeStore.getState().updateNodeData(newNodeId, extraData);
      if (!connected) {
        wireNewNode(newNodeId);
        connected = true;
      }
    }
    closeNodePicker();
  };

  const handleCreativeCategory = (category: CreativePickerCategory) => {
    const label = t(`canvas.picker.categories.${category.key}`);
    if (category.action === "upload") {
      openUpload("image/*,video/*,audio/*", { category: label, action: label, actionKey: category.key });
      return;
    }
    if (category.directKind) {
      createCreativeNode(category.directKind, {
        creativeCategory: label,
        creativeAction: label,
        creativeActionKey: category.key,
      });
      return;
    }
    createCategoryNode(category);
  };

  const handleProfessionalSelect = (kind: ProfessionalNodeKind) => {
    if (!nodePicker) return;
    const newNodeId = addProfessionalNode(kind, nodePicker.worldX, nodePicker.worldY);
    wireNewNode(newNodeId);
    closeNodePicker();
  };

  if (!nodePicker) return null;

  const panelTitle = t("canvas.picker.addNode");
  const panelSubtitle = t("canvas.picker.chooseWorkflowNode");

  return (
    <>
      <div className="wf-floating-layer fixed inset-0 z-[9998]" onClick={closeNodePicker} />
      <div
        ref={panelRef}
        className="wf-floating-layer wf-picker fixed z-[9999]"
        style={{
          left: nodePicker.x,
          top: nodePicker.y,
          width: mode === "creative" ? 368 : 344,
        }}
      >
        <input
          ref={fileInputRef}
          type="file"
          multiple
          accept={uploadAccept}
          className="hidden"
          onChange={(event) => {
            void handleFiles(event.target.files);
          }}
        />
        <div className="wf-picker-heading">
          <div className="min-w-0">
            <div className="text-base font-semibold">{panelTitle}</div>
            {panelSubtitle && <div className="mt-1 truncate text-xs" style={{ color: "var(--wf-muted)" }}>{panelSubtitle}</div>}
          </div>
        </div>

        {mode === "creative" && (
          <div className="node-picker-scroll max-h-[min(582px,calc(100dvh-92px))] overflow-y-auto px-2.5 pt-1 pb-2.5">
            {CREATIVE_PICKER_GROUPS.map((group) => (
              <section key={group.key} className="mb-0.5 last:mb-0">
                <div className="wf-picker-section">
                  {t(`canvas.picker.groups.${group.key}`)}
                </div>
                <div className="space-y-0.5">
                  {group.keys.map((key) => {
                    const category = CREATIVE_NODE_PICKER_CATEGORIES.find((item) => item.key === key);
                    return category ? <PickerCategoryButton key={category.key} category={category} onClick={() => handleCreativeCategory(category)} /> : null;
                  })}
                </div>
              </section>
            ))}
          </div>
        )}

        {mode === "professional" && (
          <>
            <div className="wf-picker-tabs">
              {PROFESSIONAL_NODE_PICKER_TABS.map((tab, i) => (
                <button
                  key={tab.key}
                  onClick={() => setActiveTab(i)}
                  aria-pressed={activeTab === i}
                >
                  {t(`canvas.picker.professional.${tab.key}`)}
                </button>
              ))}
            </div>
            <div className={`node-picker-scroll overflow-y-auto overscroll-contain px-2.5 pt-1 pb-2.5 ${PROFESSIONAL_NODE_PICKER_TABS[activeTab].key === "snippets" ? "max-h-[min(424px,calc(100dvh-144px))]" : "max-h-[min(366px,calc(100dvh-144px))]"}`}>
              {(() => {
                const tab = PROFESSIONAL_NODE_PICKER_TABS[activeTab];
                if (tab.key === "snippets") return <SnippetsTab worldX={nodePicker.worldX} worldY={nodePicker.worldY} onInserted={closeNodePicker} />;
                if (!tab.groups.length) {
                  return (
                    <div className="flex flex-col items-center justify-center py-8">
                      <span className="text-xs" style={{ color: "rgba(248,248,248,0.3)" }}>
                        {t(`canvas.picker.professional.${tab.key}`)}
                      </span>
                      <span className="mt-1 text-[10px]" style={{ color: "rgba(248,248,248,0.2)" }}>
                        {t("canvas.picker.comingSoon")}
                      </span>
                    </div>
                  );
                }
                return tab.groups.map((group) => (
                  <div key={group.key ?? "_"} className="grid gap-0.5 mb-0.5 last:mb-0">
                    {group.key && (
                      <div className="wf-picker-section">
                        {group.key === "ai" ? "AI" : t(`canvas.picker.professional.${group.key}`)}
                      </div>
                    )}
                    {group.items.map((item) => (
                      <button
                        key={item.kind}
                        draggable
                        onDragStart={(e) => {
                          e.dataTransfer.setData("application/workflow-node-kind", item.kind);
                          e.dataTransfer.effectAllowed = "copy";
                        }}
                        onClick={() => handleProfessionalSelect(item.kind)}
                        className="flex h-[30px] w-full items-center gap-2.5 rounded-xl px-2.5 text-left transition-colors duration-100 hover:bg-white/10"
                      >
                        <PickerIcon name={item.icon} size={16} style={{ color: ICON_COLOR, width: 16 }} />
                        <span className="text-sm">{item.label ?? t(`canvas.picker.professional.${item.kind}`)}</span>
                      </button>
                    ))}
                  </div>
                ));
              })()}
            </div>
          </>
        )}
      </div>
    </>
  );
}

function PickerCategoryButton({
  category,
  onClick,
}: {
  category: CreativePickerCategory;
  onClick: () => void;
}) {
  const { t } = useTranslation();
  const hasChildren = Boolean(category.options?.length || category.optionGroups?.length);
  return (
    <button
      type="button"
      onClick={onClick}
      className="group flex min-h-[54px] w-full items-center gap-3 rounded-xl px-2.5 py-2 text-left transition-colors duration-100 hover:bg-white/[0.075]"
    >
      <span
        className="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg transition-colors duration-100 group-hover:bg-white/[0.1]"
        style={{ background: "rgba(255,255,255,0.055)", color: ICON_COLOR }}
      >
        <PickerIcon name={category.icon} size={16} />
      </span>
      <span className="min-w-0 flex-1">
        <span className="block text-sm font-medium">{t(`canvas.picker.categories.${category.key}`)}</span>
        <span className="mt-0.5 block truncate text-xs" style={{ color: "var(--wf-muted)" }}>{t(`canvas.picker.descriptions.${category.key}`)}</span>
      </span>
      {hasChildren && (
        <PickerIcon
          name="chevron-right"
          className="opacity-35 transition-opacity duration-100 group-hover:opacity-80"
          size={16}
          strokeWidth={1.8}
          style={{ color: ICON_COLOR }}
        />
      )}
    </button>
  );
}
