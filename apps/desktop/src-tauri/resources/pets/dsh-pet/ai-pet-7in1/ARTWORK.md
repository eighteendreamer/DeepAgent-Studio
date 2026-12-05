# 列表三视图与动态预览素材

- 原角色与动画来源、作者及授权见 ATTRIBUTION.md 和 LICENSE-ASSETS.md；本衍生素材沿用 CC BY-NC-SA 4.0。
- 蓝毛小女仆沿用 dsh-pet 原有 `character.png` 正、侧、背三视图。
- `gpt/cover.png`、`claude/cover.png`、`gemini/cover.png`、`glm/cover.png`、`kimi/cover.png`、`grok/cover.png`：以对应 `character.png` 为身份参考生成的三视图，1536 × 512。它们是 AI 辅助补绘的衍生设定图，不是动画中截出的真实背面帧，也不代表上游原作者确认的背面设定。
- 工具：imagegen 技能的 `scripts/image_gen.py edit`，模型 `gpt-image-2`，经用户授权的 CLI/API 路径，2026-12-05。内置工具因服务错误未产出可用文件。
- 生成时使用白色背景；保留原输出，不通过去白处理损伤浅色头发、服装。
- `poster.png` 与每个角色目录内的 `poster.png` 均由真实待机视频提取，保留完整画布和透明通道。仅用作动画首次解码前的首帧，与列表三视图分离。
- 导入工具 `scripts/pet-artwork.cjs` 更新首帧及哈希，保留已有三视图；应用运行时无需访问生成服务。

六个角色使用相同提示词，各自传入其角色参考图：

```text
Use case: identity-preserve
Asset type: desktop pet collection cover
Primary request: Create a faithful turnaround sheet for the character in the attached reference. Exactly three full-body drawings in one horizontal row: FRONT on the left, exact SIDE profile facing left in the center, BACK on the right.
Constraints: Preserve this exact character's identity, chibi proportions, line art, colors, hair, costume, accessories, horns and tail. Do not redesign or simplify. Equal scale, feet on the same baseline, neutral standing pose, centered in three equal columns, generous margins, no cropping or overlap. The back view must actually show the back of the head, hair and clothes, without a face.
Scene/backdrop: Clean solid white, without any texture, checkerboard or shadows.
Composition/framing: Wide 3:1 landscape sheet. All three views fully visible.
Avoid: text, labels, logos, captions, extra characters, ground shadows.
```
