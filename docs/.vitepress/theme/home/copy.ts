import type { DocsLocale } from "./locale"

export type SiteCopy = {
  description: string
  nav: { product: string; workbench: string; agents: string; tasks: string; download: string }
  download: string
  downloadApp: string
  seeWorkbench: string
  heroTitle: string
  heroTitleEm: string
  lead: string
  footer: string
  agentsTitle: string
  agentsText: string
  agentsAlt: string
  tasksTitle: string
  tasksText: string
  tasksAlt: string
  inboxTitle: string
  inboxText: string
  inboxAlt: string
  migrateTitle: string
  migrateText: string
  skillsAlt: string
  mcpAlt: string
  channelsTitle: string
  channelsText: string
  channelsAlt: string
  platforms: string[]
  remoteTitle: string
  remoteText: string
  remoteAlt: string
  deviceTitle: string
  deviceText: string
  deviceAlt: string
  screensTitle: string
  screensText: string
  phoneAlt: string
  padAlt: string
  webAlt: string
  webCaption: string
  pages: Record<"product" | "workbench" | "agents" | "tasks" | "download", { title: string; lead: string; empty: string; note: string }>
}

const zhCN: SiteCopy = {
  description: "一个窗口，容纳本机上的每一个 AI 编程智能体。",
  nav: { product: "产品", workbench: "工作台", agents: "智能体", tasks: "任务", download: "下载" },
  download: "下载",
  downloadApp: "下载 Multara",
  seeWorkbench: "看工作台",
  heroTitle: "让智能体团队",
  heroTitleEm: "完成全栈开发",
  lead: "你的团队和智能体共用一个工作区，由负责人派发任务。",
  footer: "本地优先的 AI 编程工作台",
  agentsTitle: "多个智能体",
  agentsText: "Cursor、Claude、Codex 可以同时留在一个工作区，各自用自己的运行时、模型和并发上限。",
  agentsAlt: "智能体列表带头像，右侧聊天里创建前端专家",
  tasksTitle: "任务与小队",
  tasksText: "看板上把事情派给一个人，或派给一个小队。小队先跑队长，这一轮结束再跑其他成员。",
  tasksAlt: "任务看板：进行中、待办和已完成的卡片",
  inboxTitle: "收件箱",
  inboxText: "聊天气泡、任务和工作台里没看完的会话，会回到这里。未读条数留在侧栏，点开再看。",
  inboxAlt: "收件箱：未读会话按聊天、任务和集成筛选",
  migrateTitle: "从别的工具迁过来",
  migrateText: "Cursor、Claude、Codex 里的 Skill 和 MCP 可以在来源之间移动、复制，也可以直接展示在 Multara 里。",
  skillsAlt: "Skills 列表：来自 Multara、Claude Code 和 Cursor，可以移动或复制",
  mcpAlt: "MCP 列表：来自 Multara、Codex 和 Cursor，可以移动或复制",
  channelsTitle: "集成",
  channelsText: "在原来的聊天工具里派活，对话和回复留在 Multara。",
  channelsAlt: "添加集成：飞书、Slack、钉钉、企业微信、Telegram、微信和 QQ",
  platforms: ["飞书", "Slack", "微信", "钉钉", "企业微信", "Telegram", "QQ"],
  remoteTitle: "多设备联机",
  remoteText: "可以连上别人的电脑一起改，也可以让别人连上这台。连出去看对方的项目，连进来的人按角色决定能看什么、能改什么。",
  remoteAlt: "已连接的主机：林澄的电脑在线，工作室主机离线",
  deviceTitle: "设备",
  deviceText: "工作台里打开这台电脑上的模拟器和手机。正在运行的可以直接看画面，停着的先启动。另一台电脑上的模拟器，用 SSH 加到同一份列表。",
  deviceAlt: "设备页：iPhone 17 正在运行，旁边是 Android 模拟器和真机",
  screensTitle: "网页、手机和 iPad",
  screensText: "局域网里用浏览器打开地址，输入配对码就能用。手机把列表收成一栏，iPad 上看板仍然并排。",
  phoneAlt: "iPhone 上的收件箱",
  padAlt: "iPad 上的任务看板",
  webAlt: "浏览器里的任务看板",
  webCaption: "网页",
  pages: {
    product: {
      title: "产品",
      lead: "一个窗口，把本机上的多个 AI 编程 CLI 放进同一套目录、任务和 Git。",
      empty: "这一页还是空壳",
      note: "正文和截图下一步再补。",
    },
    workbench: {
      title: "工作台",
      lead: "文件树、Monaco、终端、Git 和聊天放在同一个视图里。",
      empty: "这一页还是空壳",
      note: "正文和截图下一步再补。",
    },
    agents: {
      title: "智能体",
      lead: "每个智能体绑定一个本机 CLI，小队由队长先跑，再轮到其他成员。",
      empty: "这一页还是空壳",
      note: "正文和截图下一步再补。",
    },
    tasks: {
      title: "任务",
      lead: "任务可以派给一个智能体，也可以派给一个小队。",
      empty: "这一页还是空壳",
      note: "正文和截图下一步再补。",
    },
    download: {
      title: "下载",
      lead: "安装包放在 GitHub Releases。这一页先链到最新版本，不写死版本号。",
      empty: "这一页还是空壳",
      note: "平台说明、Gatekeeper 提示和更新方式下一步再写。",
    },
  },
}

const en: SiteCopy = {
  description: "One window for every AI coding agent on this machine.",
  nav: { product: "Product", workbench: "Workbench", agents: "Agents", tasks: "Tasks", download: "Download" },
  download: "Download",
  downloadApp: "Download Multara",
  seeWorkbench: "See the workbench",
  heroTitle: "Let agent teams",
  heroTitleEm: "ship the full stack",
  lead: "Your team and agents share one workspace. A lead assigns the work.",
  footer: "A local-first AI coding workspace",
  agentsTitle: "Several agents",
  agentsText: "Cursor, Claude, and Codex can stay in one workspace, each with its own runtime, model, and concurrency limit.",
  agentsAlt: "Agent list with avatars, and a chat on the right creating a frontend specialist",
  tasksTitle: "Tasks and squads",
  tasksText: "Assign work on the board to one person or a squad. A squad runs the lead first, then the other members.",
  tasksAlt: "Task board with in-progress, to-do, and done cards",
  inboxTitle: "Inbox",
  inboxText: "Unfinished chats from the bubble, tasks, and the workbench come back here. The unread count stays in the sidebar until you open them.",
  inboxAlt: "Inbox of unread conversations, filtered by chat, task, and integration",
  migrateTitle: "Bring them over from other tools",
  migrateText: "Skills and MCP servers from Cursor, Claude, and Codex can be moved or copied between sources, or shown directly in Multara.",
  skillsAlt: "Skills from Multara, Claude Code, and Cursor, ready to move or copy",
  mcpAlt: "MCP servers from Multara, Codex, and Cursor, ready to move or copy",
  channelsTitle: "Integrations",
  channelsText: "Assign work from the chat app you already use. The conversation and replies stay in Multara.",
  channelsAlt: "Add an integration: Feishu, Slack, DingTalk, WeCom, Telegram, WeChat, and QQ",
  platforms: ["Feishu", "Slack", "WeChat", "DingTalk", "WeCom", "Telegram", "QQ"],
  remoteTitle: "More than one machine",
  remoteText: "Connect to someone else's computer, or let them connect to yours. You see their projects when you connect out. People who connect in get a role that decides what they can see and change.",
  remoteAlt: "Connected hosts: Lin Cheng's computer is online, the studio machine is offline",
  deviceTitle: "Device",
  deviceText: "Open the simulators and phones on this computer from the workbench. A running one shows its screen. A stopped one starts first. Simulators on another computer join the same list over SSH.",
  deviceAlt: "Device page: iPhone 17 is running, next to an Android emulator and a phone",
  screensTitle: "Web, phone, and iPad",
  screensText: "On the same network, open the address in a browser and enter the pairing code. The phone stacks the list into one column. The iPad keeps the board side by side.",
  phoneAlt: "Inbox on iPhone",
  padAlt: "Task board on iPad",
  webAlt: "Task board in the browser",
  webCaption: "Web",
  pages: {
    product: {
      title: "Product",
      lead: "One window puts the AI coding CLIs on this machine into the same folders, tasks, and Git.",
      empty: "This page is still a shell",
      note: "The write-up and screenshots come next.",
    },
    workbench: {
      title: "Workbench",
      lead: "The file tree, Monaco, terminal, Git, and chat sit in one view.",
      empty: "This page is still a shell",
      note: "The write-up and screenshots come next.",
    },
    agents: {
      title: "Agents",
      lead: "Each agent is bound to a local CLI. A squad runs the lead first, then the other members.",
      empty: "This page is still a shell",
      note: "The write-up and screenshots come next.",
    },
    tasks: {
      title: "Tasks",
      lead: "A task can go to one agent, or to a squad.",
      empty: "This page is still a shell",
      note: "The write-up and screenshots come next.",
    },
    download: {
      title: "Download",
      lead: "Installers live on GitHub Releases. This page links to the latest one and does not pin a version.",
      empty: "This page is still a shell",
      note: "Platform notes, the Gatekeeper prompt, and updates come next.",
    },
  },
}

const zhTW: SiteCopy = {
  description: "一個視窗，容納這台電腦上的每一個 AI 程式智能體。",
  nav: { product: "產品", workbench: "工作台", agents: "智能體", tasks: "任務", download: "下載" },
  download: "下載",
  downloadApp: "下載 Multara",
  seeWorkbench: "看工作台",
  heroTitle: "讓智能體團隊",
  heroTitleEm: "完成全端開發",
  lead: "你的團隊和智能體共用一個工作區，由負責人派發任務。",
  footer: "本地優先的 AI 程式工作台",
  agentsTitle: "多個智能體",
  agentsText: "Cursor、Claude、Codex 可以同時留在一個工作區，各自用自己的執行環境、模型和並行上限。",
  agentsAlt: "智能體列表帶頭像，右側聊天裡建立前端專家",
  tasksTitle: "任務與小隊",
  tasksText: "看板上把事情派給一個人，或派給一個小隊。小隊先跑隊長，這一輪結束再跑其他成員。",
  tasksAlt: "任務看板：進行中、待辦和已完成的卡片",
  inboxTitle: "收件匣",
  inboxText: "聊天氣泡、任務和工作台裡沒看完的對話，會回到這裡。未讀條數留在側欄，點開再看。",
  inboxAlt: "收件匣：未讀對話按聊天、任務和整合篩選",
  migrateTitle: "從別的工具搬過來",
  migrateText: "Cursor、Claude、Codex 裡的 Skill 和 MCP 可以在來源之間移動、複製，也可以直接展示在 Multara 裡。",
  skillsAlt: "Skills 列表：來自 Multara、Claude Code 和 Cursor，可以移動或複製",
  mcpAlt: "MCP 列表：來自 Multara、Codex 和 Cursor，可以移動或複製",
  channelsTitle: "整合",
  channelsText: "在原來的聊天工具裡派活，對話和回覆留在 Multara。",
  channelsAlt: "新增整合：飛書、Slack、釘釘、企業微信、Telegram、微信和 QQ",
  platforms: ["飛書", "Slack", "微信", "釘釘", "企業微信", "Telegram", "QQ"],
  remoteTitle: "多裝置連線",
  remoteText: "可以連上別人的電腦一起改，也可以讓別人連上這台。連出去看對方的專案，連進來的人按角色決定能看什麼、能改什麼。",
  remoteAlt: "已連線的主機：林澄的電腦在線，工作室主機離線",
  deviceTitle: "裝置",
  deviceText: "在工作台打開這台電腦上的模擬器和手機。正在運行的可以直接看畫面，停著的先啟動。另一台電腦上的模擬器，用 SSH 加到同一份列表。",
  deviceAlt: "裝置頁：iPhone 17 正在運行，旁邊是 Android 模擬器和真機",
  screensTitle: "網頁、手機和 iPad",
  screensText: "區域網路裡用瀏覽器打開網址，輸入配對碼就能用。手機把列表收成一欄，iPad 上看板仍然並排。",
  phoneAlt: "iPhone 上的收件匣",
  padAlt: "iPad 上的任務看板",
  webAlt: "瀏覽器裡的任務看板",
  webCaption: "網頁",
  pages: {
    product: {
      title: "產品",
      lead: "一個視窗，把這台電腦上的多個 AI 程式 CLI 放進同一套目錄、任務和 Git。",
      empty: "這一頁還是空殼",
      note: "正文和截圖下一步再補。",
    },
    workbench: {
      title: "工作台",
      lead: "檔案樹、Monaco、終端、Git 和聊天放在同一個視圖裡。",
      empty: "這一頁還是空殼",
      note: "正文和截圖下一步再補。",
    },
    agents: {
      title: "智能體",
      lead: "每個智能體綁定一個本機 CLI，小隊由隊長先跑，再輪到其他成員。",
      empty: "這一頁還是空殼",
      note: "正文和截圖下一步再補。",
    },
    tasks: {
      title: "任務",
      lead: "任務可以派給一個智能體，也可以派給一個小隊。",
      empty: "這一頁還是空殼",
      note: "正文和截圖下一步再補。",
    },
    download: {
      title: "下載",
      lead: "安裝包放在 GitHub Releases。這一頁先連到最新版本，不寫死版本號。",
      empty: "這一頁還是空殼",
      note: "平台說明、Gatekeeper 提示和更新方式下一步再寫。",
    },
  },
}

const ja: SiteCopy = {
  description: "このマシン上の AI コーディングエージェントを、ひとつのウィンドウに。",
  nav: { product: "製品", workbench: "ワークベンチ", agents: "エージェント", tasks: "タスク", download: "ダウンロード" },
  download: "ダウンロード",
  downloadApp: "Multara をダウンロード",
  seeWorkbench: "ワークベンチを見る",
  heroTitle: "エージェントチームで",
  heroTitleEm: "フルスタックを届ける",
  lead: "チームとエージェントが同じワークスペースを使い、担当者がタスクを振ります。",
  footer: "ローカル優先の AI コーディング作業台",
  agentsTitle: "複数のエージェント",
  agentsText: "Cursor、Claude、Codex を同じワークスペースに置けます。実行環境、モデル、同時実行数はそれぞれ別です。",
  agentsAlt: "アバター付きのエージェント一覧と、右のチャットでフロント担当を作成",
  tasksTitle: "タスクと小隊",
  tasksText: "ボード上の仕事は一人にも小隊にも渡せます。小隊はまずリーダーが動き、その後に他のメンバーが続きます。",
  tasksAlt: "進行中、未着手、完了のカードが並ぶタスクボード",
  inboxTitle: "受信トレイ",
  inboxText: "バブル、タスク、ワークベンチで見終えていない会話はここに戻ります。未読数はサイドバーに残り、開いてから確認します。",
  inboxAlt: "チャット、タスク、連携で絞り込める未読の受信トレイ",
  migrateTitle: "ほかのツールから移す",
  migrateText: "Cursor、Claude、Codex の Skill と MCP は、出典のあいだで移動・コピーでき、Multara にそのまま出せます。",
  skillsAlt: "Multara、Claude Code、Cursor の Skill。移動とコピーができる",
  mcpAlt: "Multara、Codex、Cursor の MCP。移動とコピーができる",
  channelsTitle: "連携",
  channelsText: "いつものチャットツールから仕事を渡し、会話と返信は Multara に残します。",
  channelsAlt: "連携を追加：Feishu、Slack、DingTalk、WeCom、Telegram、WeChat、QQ",
  platforms: ["Feishu", "Slack", "WeChat", "DingTalk", "WeCom", "Telegram", "QQ"],
  remoteTitle: "複数のマシン",
  remoteText: "相手のパソコンに繋ぐことも、相手をこのマシンに招くこともできます。繋ぎに行けば相手のプロジェクトが見え、招いた相手は役割に応じて閲覧と編集が決まります。",
  remoteAlt: "接続中のホスト：林澄のパソコンはオンライン、スタジオのマシンはオフライン",
  deviceTitle: "デバイス",
  deviceText: "ワークベンチから、このパソコン上のシミュレータと実機を開きます。起動中なら画面をそのまま見られ、止まっているものは先に起動します。別のパソコン上のシミュレータは SSH で同じ一覧に加わります。",
  deviceAlt: "デバイスページ：iPhone 17 が起動中で、隣に Android エミュレータと実機",
  screensTitle: "ウェブ、スマホ、iPad",
  screensText: "同じネットワークなら、ブラウザでアドレスを開いてペアリングコードを入れれば使えます。スマホは一覧を一列にし、iPad ではボードが横に並びます。",
  phoneAlt: "iPhone の受信トレイ",
  padAlt: "iPad のタスクボード",
  webAlt: "ブラウザのタスクボード",
  webCaption: "ウェブ",
  pages: {
    product: {
      title: "製品",
      lead: "ひとつのウィンドウに、このマシンの AI コーディング CLI を同じフォルダ、タスク、Git へまとめます。",
      empty: "このページはまだ枠だけです",
      note: "本文とスクリーンショットは次に足します。",
    },
    workbench: {
      title: "ワークベンチ",
      lead: "ファイルツリー、Monaco、ターミナル、Git、チャットを同じ画面に置きます。",
      empty: "このページはまだ枠だけです",
      note: "本文とスクリーンショットは次に足します。",
    },
    agents: {
      title: "エージェント",
      lead: "各エージェントは手元の CLI に結び付きます。小隊はリーダーが先に動き、その後に他のメンバーです。",
      empty: "このページはまだ枠だけです",
      note: "本文とスクリーンショットは次に足します。",
    },
    tasks: {
      title: "タスク",
      lead: "タスクは一人のエージェントにも、小隊にも渡せます。",
      empty: "このページはまだ枠だけです",
      note: "本文とスクリーンショットは次に足します。",
    },
    download: {
      title: "ダウンロード",
      lead: "インストーラは GitHub Releases にあります。このページは最新版へリンクし、バージョンは固定しません。",
      empty: "このページはまだ枠だけです",
      note: "対応環境、Gatekeeper の案内、更新方法は次に書きます。",
    },
  },
}

const ko: SiteCopy = {
  description: "이 컴퓨터의 AI 코딩 에이전트를 한 창에 모읍니다.",
  nav: { product: "제품", workbench: "워크벤치", agents: "에이전트", tasks: "작업", download: "다운로드" },
  download: "다운로드",
  downloadApp: "Multara 다운로드",
  seeWorkbench: "워크벤치 보기",
  heroTitle: "에이전트 팀이",
  heroTitleEm: "풀스택을 끝냅니다",
  lead: "팀과 에이전트가 한 작업 공간을 쓰고, 담당자가 일을 나눕니다.",
  footer: "로컬 우선 AI 코딩 작업 공간",
  agentsTitle: "여러 에이전트",
  agentsText: "Cursor, Claude, Codex를 한 작업 공간에 둘 수 있습니다. 런타임, 모델, 동시 실행 한도는 각자 따로입니다.",
  agentsAlt: "아바타가 있는 에이전트 목록과, 오른쪽 채팅에서 프론트엔드 전문가를 만드는 장면",
  tasksTitle: "작업과 스쿼드",
  tasksText: "보드의 일은 한 사람에게도, 스쿼드에도 맡길 수 있습니다. 스쿼드는 리더가 먼저 움직이고, 그다음 다른 멤버가 이어갑니다.",
  tasksAlt: "진행 중, 할 일, 완료 카드가 있는 작업 보드",
  inboxTitle: "받은편지함",
  inboxText: "말풍선, 작업, 워크벤치에서 다 보지 못한 대화는 여기로 돌아옵니다. 읽지 않은 수는 사이드바에 남고, 열어서 확인합니다.",
  inboxAlt: "채팅, 작업, 연동으로 거르는 읽지 않은 받은편지함",
  migrateTitle: "다른 도구에서 가져오기",
  migrateText: "Cursor, Claude, Codex의 Skill과 MCP는 출처 사이에서 옮기거나 복사할 수 있고, Multara에 그대로 보여줄 수도 있습니다.",
  skillsAlt: "Multara, Claude Code, Cursor의 Skill. 옮기거나 복사할 수 있음",
  mcpAlt: "Multara, Codex, Cursor의 MCP. 옮기거나 복사할 수 있음",
  channelsTitle: "연동",
  channelsText: "쓰던 채팅 도구에서 일을 맡기고, 대화와 답장은 Multara에 남깁니다.",
  channelsAlt: "연동 추가: Feishu, Slack, DingTalk, WeCom, Telegram, WeChat, QQ",
  platforms: ["Feishu", "Slack", "WeChat", "DingTalk", "WeCom", "Telegram", "QQ"],
  remoteTitle: "여러 기기",
  remoteText: "다른 사람의 컴퓨터에 접속할 수도 있고, 이 컴퓨터로 들어올 수도 있습니다. 나가서 접속하면 상대 프로젝트가 보이고, 들어온 사람은 역할에 따라 볼 수 있는 것과 고칠 수 있는 것이 정해집니다.",
  remoteAlt: "연결된 호스트: 린청의 컴퓨터는 온라인, 스튜디오 머신은 오프라인",
  deviceTitle: "기기",
  deviceText: "워크벤치에서 이 컴퓨터의 시뮬레이터와 휴대폰을 엽니다. 실행 중이면 화면을 바로 보고, 꺼져 있으면 먼저 켭니다. 다른 컴퓨터의 시뮬레이터는 SSH로 같은 목록에 넣습니다.",
  deviceAlt: "기기 페이지: iPhone 17이 실행 중이고, 옆에 Android 에뮬레이터와 실기기",
  screensTitle: "웹, 휴대폰, iPad",
  screensText: "같은 네트워크에서는 브라우저로 주소를 열고 페어링 코드를 입력하면 됩니다. 휴대폰은 목록을 한 줄로 접고, iPad에서는 보드가 나란히 남습니다.",
  phoneAlt: "iPhone의 받은편지함",
  padAlt: "iPad의 작업 보드",
  webAlt: "브라우저의 작업 보드",
  webCaption: "웹",
  pages: {
    product: {
      title: "제품",
      lead: "한 창에서 이 컴퓨터의 AI 코딩 CLI를 같은 폴더, 작업, Git으로 모읍니다.",
      empty: "이 페이지는 아직 뼈대입니다",
      note: "본문과 스크린샷은 다음에 채웁니다.",
    },
    workbench: {
      title: "워크벤치",
      lead: "파일 트리, Monaco, 터미널, Git, 채팅을 한 화면에 둡니다.",
      empty: "이 페이지는 아직 뼈대입니다",
      note: "본문과 스크린샷은 다음에 채웁니다.",
    },
    agents: {
      title: "에이전트",
      lead: "각 에이전트는 로컬 CLI에 묶입니다. 스쿼드는 리더가 먼저 움직이고, 이어서 다른 멤버가 움직입니다.",
      empty: "이 페이지는 아직 뼈대입니다",
      note: "본문과 스크린샷은 다음에 채웁니다.",
    },
    tasks: {
      title: "작업",
      lead: "작업은 에이전트 한 명에게도, 스쿼드에게도 맡길 수 있습니다.",
      empty: "이 페이지는 아직 뼈대입니다",
      note: "본문과 스크린샷은 다음에 채웁니다.",
    },
    download: {
      title: "다운로드",
      lead: "설치 파일은 GitHub Releases에 있습니다. 이 페이지는 최신 버전으로 연결하고, 버전 번호를 고정하지 않습니다.",
      empty: "이 페이지는 아직 뼈대입니다",
      note: "플랫폼 안내, Gatekeeper 안내, 업데이트 방법은 다음에 적습니다.",
    },
  },
}

const catalogs: Record<DocsLocale, SiteCopy> = { "zh-CN": zhCN, en, "zh-TW": zhTW, ja, ko }

export function siteCopy(id: DocsLocale) {
  return catalogs[id]
}
