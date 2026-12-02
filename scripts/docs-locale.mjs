import path from "node:path"

export const DOCS_LOCALES = ["zh-CN", "en", "zh-TW", "ja", "ko"]

const UI = {
  "zh-CN": {
    placeholder: "在工作台问",
    addChannel: "添加集成",
    channelBrand: "飞书",
    hostsTab: "已连接的主机",
    hostName: "名称",
    inbox: "收件箱",
    tasks: "任务",
    prompt: "创建一个前端专家，负责页面和组件。",
    promptChunks: ["创建一个", "前端专家，", "负责页面和组件。"],
    reply: "创建好了。前端专家林夏已经在列表里，负责页面和组件，运行时用 Claude Code。",
    replyMark: "创建好了",
    agentDesc: "负责页面和组件。",
    demoType: "这段登录跳转改成只接受站内路径。",
    demoDone: "页面改好了。next 不是 / 开头，或者是 // 开头的，我都丢掉。",
    demoDoneMark: "页面改好了",
    demoReply: "可以。Nova 的接口已经按 next 返回，你不用再改参数名。",
    demoReplyMark: "不用再改参数名",
  },
  en: {
    placeholder: "Ask",
    addChannel: "Add integration",
    channelBrand: "Feishu",
    hostsTab: "Connected hosts",
    hostName: "Name",
    inbox: "Inbox",
    tasks: "Tasks",
    prompt: "Create a frontend specialist for pages and components.",
    promptChunks: ["Create a frontend specialist", " for pages and components."],
    reply: "Done. Frontend specialist Lin Xia is in the list, covering pages and components, on the Claude Code runtime.",
    replyMark: "Done.",
    agentDesc: "Pages and components.",
    demoType: "Only accept in-site paths for this login redirect.",
    demoDone: "The page is updated. I drop next when it does not start with /, or when it starts with //.",
    demoDoneMark: "The page is updated",
    demoReply: "Okay. Nova's API already returns next, so you don't need to rename the parameter.",
    demoReplyMark: "don't need to rename",
  },
  "zh-TW": {
    placeholder: "在工作台問",
    addChannel: "Add integration",
    channelBrand: "Feishu",
    hostsTab: "已連線的主機",
    hostName: "名稱",
    inbox: "收件匣",
    tasks: "任務",
    prompt: "建立一個前端專家，負責頁面和元件。",
    promptChunks: ["建立一個", "前端專家，", "負責頁面和元件。"],
    reply: "建立好了。前端專家林夏已經在列表裡，負責頁面和元件，執行環境用 Claude Code。",
    replyMark: "建立好了",
    agentDesc: "負責頁面和元件。",
    demoType: "這段登入跳轉改成只接受站內路徑。",
    demoDone: "頁面改好了。next 不是 / 開頭，或者是 // 開頭的，我都丟掉。",
    demoDoneMark: "頁面改好了",
    demoReply: "可以。Nova 的介面已經按 next 返回，你不用再改參數名。",
    demoReplyMark: "不用再改參數名",
  },
  ja: {
    placeholder: "ワークベンチで",
    addChannel: "Add integration",
    channelBrand: "Feishu",
    hostsTab: "接続中のホスト",
    hostName: "名前",
    inbox: "受信トレイ",
    tasks: "タスク",
    prompt: "ページとコンポーネントを担当するフロントエンド担当を作成して。",
    promptChunks: ["ページとコンポーネントを担当する", "フロントエンド担当を作成して。"],
    reply: "作成しました。フロントエンド担当の林夏を一覧に追加し、ページとコンポーネントを担当します。ランタイムは Claude Code です。",
    replyMark: "作成しました",
    agentDesc: "ページとコンポーネントを担当。",
    demoType: "このログイン遷移はサイト内パスだけ受け付けるようにして。",
    demoDone: "ページを直しました。next が / で始まらないもの、// で始まるものは捨てています。",
    demoDoneMark: "ページを直しました",
    demoReply: "了解です。Nova の API はすでに next を返すので、引数名は変えなくて大丈夫です。",
    demoReplyMark: "引数名は変えなくて",
  },
  ko: {
    placeholder: "워크벤치에서",
    addChannel: "Add integration",
    channelBrand: "Feishu",
    hostsTab: "연결된 호스트",
    hostName: "이름",
    inbox: "받은편지함",
    tasks: "작업",
    prompt: "페이지와 컴포넌트를 맡은 프론트엔드 전문가를 만들어 줘.",
    promptChunks: ["페이지와 컴포넌트를 맡은", " 프론트엔드 전문가를 만들어 줘."],
    reply: "만들었습니다. 프론트엔드 전문가 린샤를 목록에 넣었고, 페이지와 컴포넌트를 담당합니다. 런타임은 Claude Code입니다.",
    replyMark: "만들었습니다",
    agentDesc: "페이지와 컴포넌트 담당.",
    demoType: "이 로그인 이동은 사이트 안 경로만 받게 바꿔 줘.",
    demoDone: "페이지를 고쳤습니다. next가 /로 시작하지 않거나 //로 시작하면 버립니다.",
    demoDoneMark: "페이지를 고쳤습니다",
    demoReply: "알겠습니다. Nova API는 이미 next를 돌려주니 매개변수 이름은 바꾸지 않아도 됩니다.",
    demoReplyMark: "바꾸지 않아도",
  },
}

export function docsLocale() {
  const value = process.env.DOCS_LOCALE || "zh-CN"
  if (!DOCS_LOCALES.includes(value)) throw new Error(`未知文档语言 ${value}`)
  return value
}

export function docsUi() {
  return UI[docsLocale()]
}

export function docsOut() {
  return path.resolve("docs/public/shots", docsLocale())
}
