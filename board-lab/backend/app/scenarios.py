"""Four realistic meeting replay scripts (including the user's real office-allocation audio)."""

SCENARIOS: dict[str, dict] = {
    "office_allocation_real": {
        "id": "office_allocation_real",
        "name": "Office Allocation (真实英文会议音频回放)",
        "description": "来自你刚上传的 89 段真实英文录音，已按语义合并为 14 轮完整对话",
        "language": "en",
        "turns": [
            {"speaker": "Host", "text": "I don't know, put all the PhD students together, all the professors together, that sort of thing. So the idea is that we come up with a plan. There's another group who's going to be working on the same plan later this week."},
            {"speaker": "Host", "text": "And then Andre and I have to do presentations for the university administrators on the second. So we have to come up with a plan and a quick presentation with arguments for why our plan works best. Anyone have any ideas on security stuff for putting equipment in the hall?"},
            {"speaker": "Member", "text": "Putting the photocopier and the fax in the hall should be fine — security is the same as the current building, as long as things are physically attached to the wall so they can't be removed."},
            {"speaker": "Member", "text": "It's just a question of printing sensitive documents. Do we only get one printer for 15 people? Well, one networked printer, and some people like Susan have personal printers."},
            {"speaker": "Host", "text": "Gisela has one maybe, no one else gets their own. I propose we discuss concepts first without specifics, think over lunch, and come back later today with specific room assignments."},
            {"speaker": "Host", "text": "On the map, the quarter-circles are doors, and there's one three-person room on the right with two doors going into it."},
            {"speaker": "Member", "text": "Do we need a reading room? Yes, lots of people asked for a reading room. We should leave space for that — max capacity is 18 people and there's only 15 of us."},
            {"speaker": "Member", "text": "Also two of us are only here half the time — Martin David is half the time in Geneva. Keep that in mind for planning."},
            {"speaker": "Member", "text": "The first split we can do is between administration and researchers — completely different work. Gisela is really the only administrator."},
            {"speaker": "Member", "text": "Gisela's work is quite noisy because as secretary she gets lots of phone calls and is always moving around."},
            {"speaker": "Member", "text": "So nobody should share an office with Gisela unless they're 50% time and don't overlap with her schedule — though we can't assume zero overlap."},
            {"speaker": "Host", "text": "Maybe we decide Gisela gets one of the one-person rooms — or a two-person room with the equipment like the printer or photocopier."},
            {"speaker": "Member", "text": "At least we know Gisela is going to be alone, never with a 100% staff worker. Hard to tell exact size of the one-person rooms."},
            {"speaker": "Host", "text": "The rooms aren't tiny if you look at the map. So probably she should get the fax machine too, right? Yeah, that makes sense to put the fax in there."},
        ],
    },
    "brainstorm_10for10": {
        "id": "brainstorm_10for10",
        "name": "10-for-10 办公室公共区脑暴",
        "description": "中文 12 轮：HMW 锚定、主题归簇、跑题进暂存区、收敛投票与决议待办",
        "language": "zh",
        "turns": [
            {"speaker": "Sarah", "text": "今天我们开个 10 分钟脑暴会，主题是改造办公室公共区，核心问题是：我们如何才能让公共区更适合协作？议程三件事：明确目标痛点、发散创意方案、投票选 Top 方案。"},
            {"speaker": "Dave", "text": "现在痛点很明显，大家午休后都在各自工位待着，缺乏自然交流的空间，而且噪音经常影响旁边的开发同事。"},
            {"speaker": "Sarah", "text": "好，痛点对齐了，议程第一项明确目标先过。现在开始 5 分钟静默写点子，进入脑暴发散。"},
            {"speaker": "Dave", "text": "我提一个：在茶水间旁边做个小型共享图书馆，摆大家推荐的书。"},
            {"speaker": "Laura", "text": "我觉得可以加几张懒人沙发和一张大共享长桌，方便临时拉人白板讨论。"},
            {"speaker": "Rachel", "text": "还可以放一台 Switch 玩马里奥赛车，每周五下午组一局破冰。"},
            {"speaker": "Tim", "text": "对了顺便问一句，下季度差旅报销流程是不是要改？那个好像财务还没通知。"},
            {"speaker": "Sarah", "text": "报销问题先记暂存区别跑偏。好，发散结束，开始收敛投票！"},
            {"speaker": "Dave", "text": "大共享长桌加白板墙这个最实用，我给它投一票！"},
            {"speaker": "Laura", "text": "我也投大共享长桌一票，顺便共享图书馆也很棒，值得重点标星。"},
            {"speaker": "Rachel", "text": "行，那就别争了，我们拍板第一期先做共享长桌 + 隔音白板墙，游戏角暂缓。"},
            {"speaker": "Sarah", "text": "明确两个待办：Dave 下周三前整理家具预算发财务，Laura 下周五前出一版平面摆放草图。今天会议结束！"},
        ],
    },
    "release_pricing": {
        "id": "release_pricing",
        "name": "Alcyo v1.1 发布与定价评审",
        "description": "中英混说研发产品会：方案 VS 对比表、风险标注与 DDL 分工（10 轮）",
        "language": "zh",
        "turns": [
            {"speaker": "Hsiang", "text": "今天评审 Alcyo v1.1 上线方案，HMW 是我们如何稳妥推进定价切换并保证老用户体验？议程：确认定价方案、检查平台风险、敲定发布分工。"},
            {"speaker": "PM", "text": "目前对比两个方案：方案 A 是 $1 入门版加 $29.9 一次买断，方案 B 是 $5 月度订阅。调研显示用户极度反感订阅制。"},
            {"speaker": "Ops", "text": "注意一个大风险：iPad TestFlight 外部审核权限还有 403 问题，如果强行绑商店上线可能会卡审。"},
            {"speaker": "PM", "text": "那我们先拍板采用 $1 下载 + $29.9 一次买断方案，放弃订阅制。定价议程可以打勾了。"},
            {"speaker": "Dev", "text": "macOS 的 StoreKit 2 已经跑通，Linux 暂时走激活码，但要确认激活服务器有没有单点故障？"},
            {"speaker": "Hsiang", "text": "激活服务多地区容灾先放 Parking Lot，v1.1 先单区域稳定运行。"},
            {"speaker": "QA", "text": "移除均匀点阵背景后，用户在 iPad 上对笔锋和留白的满意度明显上升。"},
            {"speaker": "Hsiang", "text": "我们最终决定 v1.1 本周五先发桌面端与网页，iPad 商店版等权限修好再跟进。"},
            {"speaker": "PM", "text": "待办记一下：我本周四前更新官网 FAQ 和 Pricing 对比文案。"},
            {"speaker": "Dev", "text": "我周五下午 6 点前完成 macOS 公证签名和 Linux 安装包回归测试。"},
        ],
    },
    "model_arch": {
        "id": "model_arch",
        "name": "端侧板书模型架构权衡",
        "description": "技术评审会：因果流程 →、指标 ↑↓ 权衡与决议沉淀（10 轮）",
        "language": "zh",
        "turns": [
            {"speaker": "Lead", "text": "今天过端侧板书模型链路，核心问题是如何让 4B 小模型画出低延迟高质量的四区板书？议程：链路延迟拆解、方案选型对比、确定下周实验。"},
            {"speaker": "ML", "text": "整条实时链路是：麦克风收音 → VAD 断句 → 本地 ASR 转写 → Qwen3.5 增量出 Op → 前端落笔渲染。"},
            {"speaker": "Sys", "text": "现在瓶颈是显存只有 6GB，如果 ASR 和 LLM 都放 GPU，会导致显存溢出、延迟飙升。"},
            {"speaker": "ML", "text": "对比两种架构：全 GPU 推理 vs CPU int8 跑语音加 GPU 独占跑 Qwen。"},
            {"speaker": "Sys", "text": "实测把 faster-whisper 放 CPU 4 线程 int8 后，GPU 显存占用大幅下降，Qwen 首字延迟更稳。"},
            {"speaker": "Lead", "text": "嗯，好，这个数据很关键。"},
            {"speaker": "ML", "text": "风险点：如果开 thinking 思考模式，单轮耗时从 0.8 秒涨到 6 秒，实时白板会卡顿。"},
            {"speaker": "Lead", "text": "决议：语音固定走 CPU int8，Qwen 实时板书默认关闭 thinking 并强制 JSON。"},
            {"speaker": "ML", "text": "待确认：中文场景下要不要给 LoRA 场景插件预留动态挂载接口？先记暂存区吧。"},
            {"speaker": "Lead", "text": "行动项：ML 本周四前补齐 3 套剧本的延迟基准报告，Sys 下周一前接通真实麦克风压测。"},
        ],
    },
}


def list_scenarios() -> list[dict]:
    return [
        {
            "id": s["id"],
            "name": s["name"],
            "description": s["description"],
            "language": s["language"],
            "turn_count": len(s["turns"]),
        }
        for s in SCENARIOS.values()
    ]
