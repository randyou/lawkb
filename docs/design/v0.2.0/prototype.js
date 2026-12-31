// 离线设计稿。仅保存界面偏好和调优差异，问答、笔记为本页示例。
'use strict';
const $ = id => document.getElementById(id);
const paths = {
 back:'M20 12H4m7-7-7 7 7 7',panel:'M3 4h18v16H3zM9 4v16',plus:'M12 5v14M5 12h14',
 search:'M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0m-2 5 6 6',
 chat:'M20 14a4 4 0 0 1-4 4H9l-5 3V7a4 4 0 0 1 4-4h8a4 4 0 0 1 4 4z',
 gear:'M9 4 10 2h4l1 2 2 1 2.5-.2 2 3.5L20 11v2l1.5 2.7-2 3.5L17 19l-2 1-1 2h-4l-1-2-2-1-2.5.2-2-3.5L4 13v-2L2.5 8.3l2-3.5L7 5zM16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0',
 book:'M12 6Q7 3 2 5v14q5-2 10 1 5-3 10-1V5q-5-2-10 1v14',
 database:'M3 6a9 3.5 0 1 0 18 0 9 3.5 0 1 0-18 0v12c0 5 18 5 18 0V6M3 12c0 5 18 5 18 0',
 up:'M12 20V4M5 11l7-7 7 7',left:'m15 6-6 6 6 6',right:'m9 6 6 6-6 6',close:'M6 6l12 12M18 6 6 18',
 copy:'M9 9h12v12H9zM5 15H3V3h12v2',note:'M12 4H4v16h16v-8M10 11l9-9 3 3-9 9-4 1z',
 undo:'M3 4v6h6M3 10a9 9 0 1 1 1.5 8',
 shield:'M12 2 3 6v6q1 7 9 10 8-3 9-10V6zM8 12l3 3 5-6',
 tune:'M3 7h8M17 7h4M3 17h3M12 17h9M17 7a3 3 0 1 1-6 0 3 3 0 1 1 6 0M12 17a3 3 0 1 1-6 0 3 3 0 1 1 6 0',
 access:'M14 4a2 2 0 1 0-4 0 2 2 0 1 0 4 0M3 8q9 3 18 0M12 10v4l-5 8M12 14l5 8',
 file:'M5 2h10l4 4v16H5zM14 2v5h5M9 12h6M9 16h6',
 layers:'M2 7l10-5 10 5-10 5zM2 12l10 5 10-5M2 17l10 5 10-5',
 info:'M22 12a10 10 0 1 0-20 0 10 10 0 1 0 20 0M12 11v6M12 7v.4',
 link:'M10 14a5 5 0 0 0 7 0l3-3a5 5 0 0 0-7-7l-2 2m3 4a5 5 0 0 0-7 0l-3 3a5 5 0 0 0 7 7l2-2',
};
const icon = key=>'<svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="'+paths[key]+'"/></svg>';
document.querySelectorAll('[data-i]').forEach(el=>el.insertAdjacentHTML('afterbegin',icon(el.dataset.i)));
document.querySelectorAll('[aria-label]').forEach(el=>{if(el.tagName==='BUTTON') el.title=el.ariaLabel});
const esc=s=>String(s).replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;');
const inSettings=()=>!$('settings').hidden;
const chatTitle=document.title;
const isMac=/Mac/.test(navigator.platform);
if(isMac)document.querySelectorAll('kbd').forEach(el=>el.textContent=el.textContent.replace('Ctrl ','⌘'));
$('back').title=isMac?'返回对话 (⌘[)':'返回对话 (Alt+←)';
$('save').title=isMac?'保存更改 (⌘S)':'保存更改 (Ctrl+S)';
let timeout;
function announce(text){
 clearTimeout(timeout);
 const area=$('status');
 if(inSettings()){$('state').textContent=text;return}
 area.textContent=text;
 timeout=setTimeout(()=>area.textContent='',3400);
}
const law=['第二十一条','第三十九条'];
const text=['在试用期中，除劳动者有本法第三十九条和第四十条第一项、第二项规定的情形外，用人单位不得解除劳动合同。','用人单位在试用期解除劳动合同的，应当向劳动者说明理由。','劳动者有下列情形之一的，用人单位可以解除劳动合同：','（一）在试用期间被证明不符合录用条件的；'];
const sample='公司可以在试用期内随时辞退员工吗？';
const byline='<div class="row byline"><img src="../../../assets/brand/app-icon.svg" alt=""><strong>LawKB</strong><span><i>'+icon('shield')+'</i>本地示例</span></div>';
const citation=i=>'<button data-ref="'+i+'" class="cite" aria-label="引用 '+(i+1)+'，劳动合同法'+law[i]+'">'+(i+1)+'</button>';
const reply=byline+'<section class="answer"><h2>仅凭“还在试用期”，公司不能随时辞退员工。</h2>'+
 '<p>《劳动合同法》限定了试用期内用人单位可以解除劳动合同的情形。公司解除合同时，还应向员工说明理由。'+citation(0)+'</p>'+
 '<p>如果公司给出的理由是“不符合录用条件”，需要有证据证明员工在试用期间不符合这些条件。'+citation(1)+'</p>'+
 '<p>你可以先核对录用时约定的条件、考核记录和解除通知中的具体理由。</p></section>'+
 '<div class="references"><h3>'+icon('book')+'引用依据 · 2</h3>'+
 law.map((title,i)=>'<button data-ref="'+i+'"><span class="cite">'+(i+1)+'</span>劳动合同法　'+title+'<small>'+(i?'不符合录用条件':'试用期解除限制')+'</small>'+icon('right')+'</button>').join('')+
 '</div><div class="row actions"><button class="flat" id="copyAnswer" title="复制回答" aria-label="复制回答">'+icon('copy')+'</button><button class="flat" id="addNote" title="记录引用笔记" aria-label="记录引用笔记">'+icon('note')+'</button></div>';
const chats=['试用期内解除劳动合同','加班工资的计算标准','离职后竞业限制期限','劳动合同到期未续签','年休假可以跨年使用吗','经济补偿金计算年限','工伤认定的申请期限'].map((title,i)=>({title,body:i?'':'<p class="ask">'+sample+'</p>'+reply,draft:''}));
let active=chats[0],ref=0,origin,notes=['',''],railVisible,showSource,opener;
const em=()=>innerWidth/parseFloat(getComputedStyle(document.documentElement).fontSize);
const overlay=()=>em()<=68 && showSource ? $('sources') : em()<54 && railVisible ? $('rail'):null;
function layout(){
 $('rail').hidden=!railVisible;$('showRail').hidden=railVisible;
 $('rail').classList.toggle('overlay',em()<54);
 $('sources').hidden=!showSource;
 $('sourceToggle').setAttribute('aria-expanded',showSource);
 $('sourceToggle').setAttribute('aria-label',showSource?'收起法条原文':'查看法条原文');
 const current=overlay();
 for(const id of ['rail','sources','conversation']){
  $(id).inert=!!current && $(id)!==current;
  if($(id)===current){$(id).setAttribute('role','dialog');$(id).setAttribute('aria-modal','true')}
  else if(id!=='conversation'){$(id).removeAttribute('role');$(id).removeAttribute('aria-modal')}
 }
}
let previousWidth=0;
function adapt(){
 if(inSettings())return;
 const width=em();
 if(!previousWidth||(width<54)!==(previousWidth<54))railVisible=width>=54;
 if(!previousWidth||(width<=68)!==(previousWidth<=68))showSource=width>68&&active===chats[0];
 previousWidth=width;layout()
}
function showLaw(i,focus=false){
 ref=i;$('page').textContent=(i+1)+' / 2';$('prev').disabled=!i;$('next').disabled=!!i;
 $('law').innerHTML='<h2 tabindex="-1" id="lawTitle">'+law[i]+(i?'（节选）':'')+'</h2>'+
 (i?'<p>'+text[2]+'</p><p><mark>'+text[3]+'</mark></p>':'<p>'+text[0].replace('用人单位不得解除劳动合同。','<mark>用人单位不得解除劳动合同。</mark>')+'</p><p>'+text[1]+'</p>');
 $('related').innerHTML='<h3 class="muted">关联条文</h3><button data-ref="'+(1-i)+'" class="flat"><strong>'+law[1-i]+icon('right')+'</strong><span>'+(i?'试用期解除劳动合同的限制和说明义务':'用人单位可以解除劳动合同的情形')+'</span></button>';
 document.querySelector('.paper').scrollTop=0;
 if(focus)$('lawTitle').focus()
}
function closeLaw(){showSource=false;layout();(origin?.isConnected?origin:$('sourceToggle')).focus()}
$('prev').onclick=()=>showLaw(0,true);$('next').onclick=()=>showLaw(1,true);
$('closeSource').onclick=closeLaw;
function openLaw(i,button){
 if(!showSource||!$('sources').contains(button))origin=button;
 showSource=true;layout();showLaw(i,true);
}
$('sourceToggle').onclick=e=>showSource?closeLaw():openLaw(ref,e.currentTarget);
document.addEventListener('click',e=>{
 const button=e.target.closest('[data-ref]');if(button)openLaw(+button.dataset.ref,button);
});
$('showRail').onclick=()=>{railVisible=true;layout();$('newChat').focus()};
$('hideRail').onclick=()=>{railVisible=false;layout();$('showRail').focus()};
async function copy(s){try{await navigator.clipboard.writeText(s);announce('已复制')}catch{announce('无法访问剪贴板，请手动选择文字复制')}}
$('copy').onclick=()=>copy('《劳动合同法》'+$('law').innerText);
function memo(){
 $('anchor').textContent='《劳动合同法》'+law[ref]+' · 仅保留到页面关闭';
 $('memoText').value=notes[ref];$('memo').returnValue='';$('memo').showModal();$('memoText').focus()
}
$('note').onclick=memo;
$('memo').onclose=()=>{if($('memo').returnValue==='save'){notes[ref]=$('memoText').value;announce('本页笔记已更新')}};
function historyList(){
 let html='',group='';
 for(const item of [...chats.slice(7).reverse(),...chats.slice(0,7)]){
  if(!item.title.includes($('find').value.trim()))continue;
  const n=chats.indexOf(item),day=n<3||n>=7?'今天':'过去 7 天';
  if(day!==group){html+='<h2 class="group">'+day+'</h2>';group=day}
  html+='<button class="flat wide" data-chat="'+n+'" aria-current="'+(active===item)+'" title="'+esc(item.title)+'">'+icon('chat')+'<span>'+esc(item.title)+'</span></button>'
 }
 $('history').innerHTML=html||'<p class="muted">没有匹配的对话</p>'
}
function renderChat(){
 historyList();$('chatTitle').textContent=active.title;$('question').value=active.draft;$('send').disabled=!active.draft.trim();
 $('timeline').innerHTML=active.body||'<h2>从一个具体问题开始</h2><p>本设计稿仅演示引用核对与证据不足状态。可返回首个示例对话查看完整回答。</p>';
 if($('copyAnswer')){$('copyAnswer').onclick=()=>copy(document.querySelector('.answer').innerText);$('addNote').onclick=memo}
 $('sourceToggle').hidden=active!==chats[0];
}
function selectChat(item){
 active=item;if(em()<54)railVisible=false;
 showSource=em()>68&&active===chats[0];layout();renderChat();$('question').focus();$('messages').scrollTop=$('messages').scrollHeight;
}
$('history').onclick=e=>{const b=e.target.closest('[data-chat]');if(b)selectChat(chats[b.dataset.chat])};
$('find').oninput=historyList;
$('newChat').onclick=()=>{const item={title:'新对话',body:'',draft:''};chats.push(item);$('find').value='';selectChat(item)};
$('question').oninput=e=>{active.draft=e.target.value;$('send').disabled=!active.draft.trim()};
$('question').onkeydown=e=>{if(!e.isComposing&&e.keyCode!==229&&e.key==='Enter'&&!e.shiftKey){e.preventDefault();if(active.draft.trim())$('composer').requestSubmit()}};
$('composer').onsubmit=e=>{
 e.preventDefault();const q=active.draft.trim();if(!q)return;
 if(!active.body)active.title=q.slice(0,32);
 active.body+='<p class="ask">'+esc(q)+'</p>'+byline+'<p>当前示例没有足够的条文支持这个问题。请补充具体条件，或查看首个示例对话中的引用。</p>';
 active.draft='';renderChat();$('messages').scrollTop=$('messages').scrollHeight;$('question').focus();announce('示例检索完成，证据不足。')
};
showLaw(0);renderChat();window.addEventListener('resize',adapt);

// 来自同目录 tuning.defaults.json 的静态快照，支持 file:// 离线预览。
const defaults={
  "schema_version": 1,
  "search": {
    "result_limit": 10,
    "evidence_limit": 6
  },
  "evidence": {
    "schema_version": 1,
    "id": "lawkb-refusal-v4",
    "dense": {
      "model_thresholds": {
        "BAAI/bge-small-zh-v1.5": 0.605
      },
      "semantic_only_margin": 0.03,
      "polarity_override_margin": 0.1,
      "textual_floor_margin": 0.05
    },
    "cjk_overlap": {
      "strong_min_bigrams": 2,
      "strong_min_runs": 2,
      "strong_min_coverage_percent": 15,
      "strong_exact_phrase_min_bigrams": 4,
      "strong_exact_phrase_min_coverage_percent": 50,
      "very_strong_min_bigrams": 3,
      "very_strong_min_coverage_percent": 20,
      "very_strong_exact_phrase_min_coverage_percent": 60
    },
    "latin_overlap": {
      "strong_min_words": 3,
      "strong_min_coverage_percent": 60,
      "very_strong_min_words": 4,
      "very_strong_min_coverage_percent": 75
    },
    "title_parsing": {
      "min_title_chars": 3,
      "max_title_chars": 48,
      "after_nation_max_chars": 40,
      "before_article_max_chars": 24,
      "short_at_boundary_max_chars": 18,
      "boundary_lookahead_chars": 4,
      "domestic_short_prefix": "我国",
      "invalid_legal_title_mentions": [
        "法律规定",
        "相关法律",
        "根据规定",
        "按照规定",
        "有关规定",
        "条的规定"
      ],
      "weak_suffixes": [
        "规定",
        "解释",
        "决定",
        "规则",
        "意见",
        "通知",
        "批复",
        "准则"
      ],
      "authorities": [
        "中华人民共和国",
        "最高人民法院",
        "最高人民检察院",
        "国务院",
        "委员会",
        "人民政府"
      ],
      "context_markers": [
        "需要知道",
        "想了解",
        "请问",
        "查询",
        "查一下",
        "根据",
        "依据",
        "按照",
        "依照",
        "关于",
        "对于",
        "知道",
        "了解",
        "这个",
        "那个",
        "适用于",
        "适用"
      ]
    },
    "lexicons": {
      "cjk_function_chars": "的了是有在和与及或对为将把被这那哪些什么怎么怎样如何是否能够可以应当需要规定情况时候吗呢啊吧",
      "generic_legal_bigrams": [
        "需要",
        "规定",
        "情况",
        "时候",
        "什么",
        "怎么",
        "怎样",
        "如何",
        "可以",
        "应当",
        "应该",
        "是否",
        "有关",
        "相关",
        "问题",
        "法律",
        "法规",
        "律文",
        "文件",
        "材料",
        "办理",
        "提交",
        "申请",
        "要求",
        "已经",
        "没有",
        "但没",
        "有没",
        "么办",
        "哪些",
        "这个",
        "本次",
        "某次"
      ],
      "latin_stop_words": [
        "the",
        "a",
        "an",
        "is",
        "are",
        "was",
        "were",
        "be",
        "been",
        "to",
        "of",
        "and",
        "or",
        "for",
        "in",
        "on",
        "with",
        "by",
        "from",
        "what",
        "how",
        "which",
        "who",
        "whom",
        "when",
        "where",
        "this",
        "that",
        "these",
        "those",
        "it",
        "its",
        "as",
        "at",
        "do",
        "does",
        "did",
        "can",
        "could",
        "should",
        "would",
        "may",
        "might",
        "not",
        "no",
        "law",
        "laws",
        "legal",
        "rule",
        "rules",
        "regulation",
        "regulations",
        "article",
        "section",
        "provision",
        "provisions",
        "say",
        "says"
      ],
      "foreign_jurisdiction_groups": [
        {
          "code": "us",
          "aliases": [
            "united states",
            "usa",
            "california",
            "new york",
            "texas",
            "美国",
            "加州",
            "加利福尼亚",
            "纽约州",
            "德克萨斯",
            "得克萨斯"
          ]
        },
        {
          "code": "uk",
          "aliases": [
            "united kingdom",
            "england",
            "wales",
            "scotland",
            "英国",
            "英格兰"
          ]
        },
        {
          "code": "eu",
          "aliases": [
            "european union",
            "欧盟",
            "欧洲联盟"
          ]
        },
        {
          "code": "de",
          "aliases": [
            "germany",
            "德国"
          ]
        },
        {
          "code": "fr",
          "aliases": [
            "france",
            "法国"
          ]
        },
        {
          "code": "jp",
          "aliases": [
            "japan",
            "日本"
          ]
        },
        {
          "code": "kr",
          "aliases": [
            "south korea",
            "korea",
            "韩国"
          ]
        },
        {
          "code": "sg",
          "aliases": [
            "singapore",
            "新加坡"
          ]
        },
        {
          "code": "ca",
          "aliases": [
            "canada",
            "加拿大"
          ]
        },
        {
          "code": "au",
          "aliases": [
            "australia",
            "澳大利亚"
          ]
        },
        {
          "code": "in",
          "aliases": [
            "india",
            "印度"
          ]
        },
        {
          "code": "ru",
          "aliases": [
            "russia",
            "俄罗斯"
          ]
        },
        {
          "code": "hk",
          "aliases": [
            "hong kong",
            "香港"
          ]
        },
        {
          "code": "mo",
          "aliases": [
            "macau",
            "macao",
            "澳门"
          ]
        },
        {
          "code": "tw",
          "aliases": [
            "taiwan",
            "台湾"
          ]
        }
      ],
      "impossible_scenario_cues": [
        "火星",
        "星际",
        "银河系",
        "外星",
        "月球",
        "时间旅行",
        "永动机",
        "太空电梯",
        "曲率引擎",
        "戴森球"
      ],
      "human_language_cues": [
        "请问",
        "怎么",
        "怎样",
        "如何",
        "什么",
        "哪些",
        "哪个",
        "谁",
        "何时",
        "多少",
        "为什么",
        "是否",
        "能否",
        "可以",
        "应当",
        "应该",
        "规定",
        "适用",
        "属于",
        "构成",
        "需要",
        "处理",
        "怎么办",
        "吗",
        "呢"
      ],
      "legal_title_suffixes": [
        "法典",
        "法律",
        "条例",
        "规定",
        "办法",
        "细则",
        "解释",
        "决定",
        "规则",
        "意见",
        "通知",
        "批复",
        "准则",
        "法"
      ],
      "legal_title_boundaries": [
        "第",
        "规定",
        "的",
        "中",
        "里",
        "关于",
        "对于",
        "适用",
        "怎么",
        "如何",
        "什么",
        "有",
        "是否",
        "要求",
        "可以",
        "应当",
        "应该",
        "吗",
        "呢",
        "在",
        "对",
        "根据",
        "依据",
        "按照",
        "依照"
      ],
      "claim_direction": {
        "permission": [
          "可以",
          "允许",
          "许可",
          "授权",
          "准许",
          "有权",
          "有权利",
          "享有",
          "准予",
          "有权要求"
        ],
        "prohibition": [
          "不得",
          "禁止",
          "不准",
          "不允许",
          "不能",
          "严禁",
          "不可以",
          "无权",
          "没有权利",
          "没有权",
          "不享有",
          "不应当",
          "禁止性规定",
          "不授权",
          "不许可"
        ],
        "obligation": [
          "必须",
          "应当",
          "有义务",
          "有责任",
          "强制要求",
          "须要",
          "务必",
          "需要",
          "负有",
          "不得不",
          "要求"
        ],
        "exemption": [
          "无需",
          "无须",
          "不必",
          "不需要",
          "不用",
          "免于",
          "不负有",
          "没有义务",
          "不承担",
          "不要求",
          "可免于"
        ],
        "open_questions": [
          "是否",
          "能否",
          "可否",
          "是不是",
          "能不能",
          "可不可以",
          "有没有",
          "要不要",
          "需不需要",
          "有什么",
          "如何",
          "哪些",
          "什么",
          "多久",
          "多少",
          "怎样",
          "怎么办"
        ],
        "universal": [
          "一律",
          "无条件",
          "任何情况下",
          "一概",
          "绝对",
          "所有情况下",
          "不论何种情况"
        ],
        "exceptions": [
          "除外",
          "除非",
          "另有规定",
          "但是",
          "例外",
          "但经",
          "但有",
          "经批准的"
        ]
      },
      "polarity_cues": [
        "不得",
        "禁止",
        "未经",
        "不适用",
        "除外",
        "例外",
        "但书",
        "不承担",
        "不负责"
      ]
    }
  }
};
const words={
 result_limit:'检索结果数',evidence_limit:'回答引用上限',
 'BAAI/bge-small-zh-v1.5':'语义相似度阈值',semantic_only_margin:'纯语义命中余量',polarity_override_margin:'方向冲突判定余量',textual_floor_margin:'文本匹配下限余量',
 strong_min_bigrams:'强匹配 · 最少二元组',strong_min_runs:'强匹配 · 最少连续片段',strong_min_coverage_percent:'强匹配 · 最低覆盖率 (%)',strong_exact_phrase_min_bigrams:'短语强匹配 · 最少二元组',strong_exact_phrase_min_coverage_percent:'短语强匹配 · 最低覆盖率 (%)',very_strong_min_bigrams:'极强匹配 · 最少二元组',very_strong_min_coverage_percent:'极强匹配 · 最低覆盖率 (%)',very_strong_exact_phrase_min_coverage_percent:'短语极强匹配 · 最低覆盖率 (%)',strong_min_words:'强匹配 · 最少单词',very_strong_min_words:'极强匹配 · 最少单词',
 min_title_chars:'法名最短字数',max_title_chars:'法名最长字数',after_nation_max_chars:'国家名后最大字数',before_article_max_chars:'条号前最大字数',short_at_boundary_max_chars:'边界短名最大字数',boundary_lookahead_chars:'边界向后检查字数',domestic_short_prefix:'国内法简称前缀',invalid_legal_title_mentions:'排除的泛称',weak_suffixes:'弱后缀',authorities:'发文机关',context_markers:'上下文标记',
 cjk_function_chars:'中文虚词字符',generic_legal_bigrams:'法律通用二元组',latin_stop_words:'拉丁文停用词',foreign_jurisdiction_groups:'其他法域及别名',impossible_scenario_cues:'虚构情境提示词',human_language_cues:'自然语言提示词',legal_title_suffixes:'法名后缀',legal_title_boundaries:'法名边界',permission:'许可',prohibition:'禁止',obligation:'义务',exemption:'豁免',open_questions:'开放式提问',universal:'绝对化主张',exceptions:'例外情形',polarity_cues:'方向提示词'
};
const pages=[
 ['access','界面与无障碍','access','调整阅读和操作方式。界面预览立即生效，取消可恢复。'],
 ['data','工作区与资料','database','本地示例工作区。此页仅展示功能位置。'],
 ['search','检索调优','tune','调整一次检索返回的条文数量和回答使用的引用数量。'],
 ['dense','证据与拒答','shield','设置语义证据的判定条件。下调余量越大，有文本支持时允许的分数越低。'],
 ['cjk_overlap','中文匹配','file','按中文二元组和连续片段判断文本匹配程度。'],
 ['latin_overlap','拉丁文匹配','file','设置单词数量和覆盖率。'],
 ['title_parsing','法名与条号','book','调整法名长度、边界与上下文提示词。列表使用 JSON 数组。'],
 ['lexicons','词表与主张方向','layers','配置法域和主张方向。列表整体替换，请保留 JSON 结构。'],
 ['model','模型与生成','chat','外部生成默认关闭。此页仅展示功能位置。'],
 ['maintain','索引与备份','undo','维护当前工作区。此页仅展示功能位置。'],
 ['config','调优配置','gear','仅列出已保存的用户差异。未列出的项沿用随包预设。']
];
function numericMax(page,key){
 if(page==='dense')return key.includes('/')?1:.5;
 if(key==='evidence_limit')return 8;
 if(page==='search'||key.endsWith('_percent'))return 100;
 if(page==='title_parsing')return key==='boundary_lookahead_chars'?16:128;
 return ['strong_min_bigrams','strong_min_runs'].includes(key)?32:64;
}
const entries=[];
function collect(obj,path=''){
 for(const [key,v] of Object.entries(obj)){
  if(key==='schema_version'||key==='id')continue;
  const id=path+'/'+key.replaceAll('~','~0').replaceAll('/','~1');
  if(!Array.isArray(v)&&typeof v==='object')collect(v,id);
  else entries.push({id,key,v,page:id.startsWith('/search/')?'search':id.split('/')[2],name:words[key]})
 }
}
collect(defaults);
const storageKey='lawkb.preview.v02';
const prefs={theme:'light',scale:100,announce:true,motion:true};
let saved={},ui={...prefs},draft,prefDraft,old=null,tab='dense',filter='',dirty=false;
const equal=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
try{
 const data=JSON.parse(localStorage.getItem(storageKey)||'{}');
 if(data.ui)ui={...prefs,...data.ui};
 if(data.saved)saved=data.saved;
}catch{}
function applyUI(s){
 document.documentElement.dataset.theme=s.theme;
 document.documentElement.style.setProperty('--font',16*s.scale/100+'px');
 adapt()
}
applyUI(ui);
function persist(){
 try{localStorage.setItem(storageKey,JSON.stringify({saved,ui}));return true}
 catch{return false}
}
function report(){
 dirty=!equal(draft,saved)||!equal(prefDraft,ui);
 $('state').textContent=dirty?'有未保存的更改':Object.keys(saved).length?'已自定义 '+Object.keys(saved).length+' 项':'正在使用程序预设';
 $('save').disabled=!dirty;
 $('undo').hidden=!old;
 $('reset').disabled=!(Object.keys(saved).length||Object.keys(draft).length);
}
function category(id,focus=false){
 tab=id;filter='';$('settingSearch').value='';$('compact').value=id;
 document.querySelectorAll('[data-tab]').forEach(b=>b.setAttribute('aria-current',b.dataset.tab===tab));
 draw();if(focus)$('heading').focus();
}
$('categories').innerHTML=pages.map(([id,name,i],n)=>([0,2,8].includes(n)?'<h2 class="group">'+({0:'常规',2:'检索与证据',8:'系统'})[n]+'</h2>':'')+
 '<button class="wide flat" data-tab="'+id+'">'+icon(i)+name+'</button>').join('');
$('compact').innerHTML=pages.map(([id,name])=>'<option value="'+id+'">'+name+'</option>').join('');
$('categories').onclick=e=>{const b=e.target.closest('[data-tab]');if(b)category(b.dataset.tab,true)};
$('compact').onchange=e=>category(e.target.value);
$('settingSearch').oninput=e=>{filter=e.target.value.trim().toLowerCase();draw()};
const notice=s=>'<div class="info"><i>'+icon('info')+'</i>'+s+'</div>';
const infoRow=(s,t)=>'<div class="field"><div class="explain"><strong>'+s+'</strong><small>'+t+'</small></div></div>';
const accessRows=[
 ['theme','外观','高对比度同时加强文字、边界与焦点。',{light:'浅色',dark:'深色',contrast:'高对比度'}],
 ['scale','界面缩放','放大文字和控件，窄窗口自动切换为单栏。',{100:'100%',125:'125%',150:'150%',175:'175%',200:'200%'}],
 ['announce','播报回答摘要','示例切换仅保存偏好。原生端始终播报错误和任务完成。'],
 ['motion','减少动态效果','预览无动画。原生端同时尊重系统的减少动态效果设置。']
];
const desc={
 result_limit:'最多返回的条文数，范围 1–100 条',evidence_limit:'范围 1–8 条，且不超过检索结果数',
 'BAAI/bge-small-zh-v1.5':'判断语义证据是否达到基础分数',
 semantic_only_margin:'缺少文本匹配时，在基础分数上增加',
 polarity_override_margin:'存在方向冲突时，要求更高的语义分数',
 textual_floor_margin:'有文本支持时，允许从基础分数下调'
};
function draw(){
 const p=pages.find(it=>it[0]===tab);
 $('heading').textContent=filter?'搜索结果':p[1];$('intro').textContent=filter?'按页签、名称或配置键查找':p[3];
 let h='';
 if(filter||tab==='access'){
  for(const [id,name,help,options] of accessRows){
   if(filter&&!('界面与无障碍'+id+name+help).includes(filter))continue;
   h+='<div class="field"><div class="explain"><label for="'+id+'">'+name+'</label><small id="'+id+'Hint">'+help+'</small></div>'+
    (options?'<select id="'+id+'" data-ui="'+id+'" aria-describedby="'+id+'Hint">'+Object.entries(options).map(([k,v])=>'<option value="'+k+'" '+(String(prefDraft[id])===k?'selected':'')+'>'+v+'</option>').join('')+'</select>':
    '<input type="checkbox" id="'+id+'" data-ui="'+id+'" aria-describedby="'+id+'Hint" '+(prefDraft[id]?'checked':'')+'>')+'</div>';
  }
  if(!filter)h+=notice('键盘操作　F6 切换区域，Tab 移动焦点，Esc 逐层退出，返回对话。')
 }
 if(filter){
  h+=pages.filter(([id,name])=>['data','model','maintain','config'].includes(id)&&name.includes(filter)).map(([id,name])=>'<button data-open="'+id+'">'+name+'</button>').join('')
 }else if(tab==='data')h=infoRow('劳动法规','打开或切换工作区 · 导入 Markdown / 文本')+infoRow('检索范围','法域、来源、包含与排除标签 · 清除筛选')+infoRow('笔记管理','查看笔记、追加内容、核对原文修订');
 else if(tab==='model')h=infoRow('本地嵌入模型','BAAI/bge-small-zh-v1.5 · 切换模型包')+infoRow('外部回答生成 · 已关闭','服务地址、模型、凭据环境变量名。发送前需单独同意。');
 else if(tab==='maintain')h=infoRow('索引状态','刷新状态、重建索引、恢复可用代际、清理旧代际')+infoRow('工作区备份','创建备份、恢复到新的空目录');
 else if(tab==='config')h='<h3>tuning.user.json</h3><pre style="white-space:pre-wrap">'+esc(JSON.stringify({schema_version:1,base_policy_id:defaults.evidence.id,overrides:saved},null,2))+'</pre>'+notice('预览只在本浏览器保存差异。桌面版将保存到用户配置目录。');
 if(!filter&&tab==='dense')h+='<h3>语义匹配<span class="groupnote">BAAI/bge-small-zh-v1.5</span></h3>';
 let lastPage='';
 for(const [n,f] of entries.entries()){
  const {id,key,name,v,page}=f,section=pages.find(pg=>pg[0]===page)[1];
  if(filter?!(id+' '+name+' '+section).toLowerCase().includes(filter):page!==tab)continue;
  if(filter&&lastPage!==page){h+='<h3>'+section+'</h3>';lastPage=page}
  const value=draft[id]??v,number=typeof v==='number',list=Array.isArray(v),hint='h'+n;
  const explanation=desc[key]||id.split('/').slice(2).join(' › ');
  const control=' id="f'+n+'" data-n="'+n+'" aria-describedby="'+hint+'"';
  h+='<div class="field'+(number?'':' big')+'"><div class="explain"><label for="f'+n+'">'+name+'<span class="changed" id="c'+n+'">'+(id in draft?'自定义':'')+'</span></label><small id="'+hint+'">'+esc(explanation)+' · 预设 '+(list?v.length+' 项':esc(v))+'</small></div>';
  if(number){
   const min=page==='dense'?0:1,max=numericMax(page,key),step=page==='dense'?'0.001':1;
   const bounds=' min="'+min+'" max="'+max+'" step="'+step+'" value="'+esc(value)+'"';
   h+='<div class="row">'+(['dense','search'].includes(page)?'<input type="range" aria-label="'+name+'滑块" aria-describedby="'+hint+'" data-range="'+n+'"'+bounds+'>':'')+
    '<input type="number"'+control+bounds+' required></div>';
  }else h+=list?'<textarea rows="4"'+control+'>'+esc(typeof value==='string'?value:JSON.stringify(value,null,2))+'</textarea>':'<input type="text"'+control+' value="'+esc(value)+'">';
  h+='</div>'
 }
 if(!filter&&tab==='dense')h+=notice('调整阈值可能改变拒答结果。保存后仅对新问题生效，已有回答保持原样。');
 $('fields').innerHTML=h||'<p>未找到匹配设置，请尝试其他关键词。</p>';$('detail').scrollTop=0
}
$('fields').onclick=e=>{if(e.target.dataset.open)category(e.target.dataset.open,true)};
$('fields').oninput=e=>{
 const el=e.target,k=el.dataset.ui;
 if(k){prefDraft[k]=el.type==='checkbox'?el.checked:k==='scale'?+el.value:el.value;applyUI(prefDraft);report();return}
 const n=el.dataset.n??el.dataset.range;if(n===undefined)return;
 $('f'+n).removeAttribute('aria-invalid');
 const f=entries[n];let v=el.value;
 if(typeof f.v==='number'){
  if(v!=='')v=Number(v);
  if(el.type==='range')$('f'+n).value=v;
  else {const slider=document.querySelector('[data-range="'+n+'"]');if(slider&&v!=='')slider.value=v}
 }else if(Array.isArray(f.v)){try{const list=JSON.parse(v);if(Array.isArray(list))v=list}catch{}}
 if(equal(v,f.v))delete draft[f.id];else draft[f.id]=v;
 $('c'+n).textContent=f.id in draft?'自定义':'';
 report()
};
function validate(){
 const all=Object.fromEntries(entries.map(f=>[f.key,draft[f.id]??f.v]));
 for(const f of entries){
  const el=$('f'+entries.indexOf(f)),v=draft[f.id]??f.v;
  if(f.key==='evidence_limit'&&(!Number.isInteger(v)||v<1||v>8))return [f,'回答引用上限须为 1–8 条'];
  if(el&&!el.checkValidity())return [f,'请检查数值范围与步长'];
  if(typeof f.v==='number'&&(!Number.isFinite(v)||v>numericMax(f.page,f.key)||(f.page==='dense'?v<0||Math.abs(v*1000-Math.round(v*1000))>1e-7:!Number.isInteger(v)||v<1)))return [f,'数值超出范围'];
  if(typeof f.v==='string'&&!v.trim())return [f,'不能为空'];
  if(Array.isArray(f.v)&&(!Array.isArray(v)||!v.length||v.some(x=>typeof f.v[0]==='string'?typeof x!=='string'||!x.trim():!x?.code||!Array.isArray(x.aliases))))return [f,'请检查 JSON 列表']
 }
 const issue=(key,t)=>[entries.find(f=>f.key===key),t];
 if(all.evidence_limit>all.result_limit)return issue('evidence_limit','引用上限不能超过结果数');
 if(all.min_title_chars>all.max_title_chars)return issue('min_title_chars','最短字数不能超过最长字数');
 if(all.semantic_only_margin>all.polarity_override_margin)return issue('semantic_only_margin','不能大于方向冲突余量');
 const k='BAAI/bge-small-zh-v1.5';
 if(all[k]+all.polarity_override_margin>1||all[k]<all.textual_floor_margin)return issue(k,'阈值加方向余量须 ≤ 1，且阈值须 ≥ 下调量');
 for(const f of entries.filter(it=>it.key.startsWith('very_strong')||it.key==='strong_exact_phrase_min_bigrams')){
  const lower=entries.find(g=>g.page===f.page&&g.key===f.key.replace(/^very_/,'').replace(/^strong_exact_phrase_min_bigrams$/,'strong_min_bigrams'));
  if((draft[f.id]??f.v)<(draft[lower.id]??lower.v))return [f,'不能小于对应的强匹配要求'];
 }
}
// 切换视图只改变可见性。保留对话节点、草稿、选区、引用和各区阅读位置。
let returnPoints=[];
function openSettings(){
 if(inSettings())return;
 opener=document.activeElement;
 const panels=[$('messages'),$('history'),document.querySelector('.paper'),$('question')];
 returnPoints=panels.map(el=>[el,el.scrollTop]);
 draft=structuredClone(saved);prefDraft={...ui};old=null;
 clearTimeout(timeout);$('status').textContent='';
 $('chat').hidden=true;$('settings').hidden=false;
 document.title='设置 · '+chatTitle;
 category(tab);report();
 $('settings').scrollTop=0;
 $('settingSearch').focus();
 announce('已进入设置，当前分类为'+$('heading').textContent);
}
$('settingsBtn').onclick=openSettings;
function returnToChat(){
 $('settings').hidden=true;$('chat').hidden=false;
 document.title=chatTitle;
 applyUI(ui);
 for(const [el,y] of returnPoints)el.scrollTop=y;
 const fallback=overlay()===$('rail')?$('settingsBtn'):overlay()?$('closeSource'):$('question');
 const visible=opener?.isConnected&&opener!==document.body&&!opener.closest('[hidden],[inert]')&&opener.getClientRects().length;
 const target=visible?opener:fallback;
 target.focus({preventScroll:true});
 target.scrollIntoView({block:'nearest',inline:'nearest'});
}
function requestClose(){
 if(!dirty)return returnToChat();
 $('confirmExit').showModal();$('keep').focus();
}
$('abandon').onclick=()=>{$('confirmExit').close();returnToChat()};
$('keep').onclick=()=>$('confirmExit').close();
$('discard').onclick=requestClose;$('back').onclick=requestClose;
$('reset').onclick=()=>{
 old={saved,draft};saved={};draft={};const ok=persist();draw();report();$('undo').focus();announce(ok?'已还原调优预设':'仅本页已还原')
};
$('undo').onclick=()=>{
 ({saved,draft}=old);old=null;const ok=persist();draw();report();$('reset').focus();announce(ok?'已撤销还原':'仅本页已撤销')
};
$('save').onclick=()=>{
 const issue=validate();
 if(issue){
  const [f,msg]=issue;category(f.page);const n=entries.indexOf(f),el=$('f'+n);
  el.setAttribute('aria-invalid','true');$('h'+n).textContent+= ' · '+msg;el.focus();announce(msg);return
 }
 const fromButton=document.activeElement===$('save');
 ui={...prefDraft};saved=structuredClone(draft);old=null;
 const ok=persist();
 report();
 if(tab==='config'&&!filter)draw();
 announce(ok?'已保存，下一次提问生效':'无法持久保存，仅本页生效');
 if(fromButton)$('state').focus()
};
document.addEventListener('keydown',e=>{
 if(e.isComposing||e.keyCode===229||$('memo').open||$('confirmExit').open)return;
 const mod=e.ctrlKey||e.meta;
 if(mod&&e.key===','){e.preventDefault();openSettings();return}
 const prefsOpen=inSettings(),over=overlay();
 if(prefsOpen){
  if(mod&&e.key.toLowerCase()==='f'){
   e.preventDefault();$('settingSearch').focus();$('settingSearch').select();return
  }
  if(mod&&e.key.toLowerCase()==='s'){
   e.preventDefault();if(!$('save').disabled)$('save').click();return
  }
  if(e.key==='Escape'&&$('settingSearch').value){
   e.preventDefault();category(tab);$('settingSearch').focus();return
  }
  if(e.key==='Escape'||(e.altKey&&e.key==='ArrowLeft')||(e.metaKey&&e.key==='[')){
   e.preventDefault();requestClose();return
  }
 }
 if(!prefsOpen&&mod&&e.key.toLowerCase()==='n'&&!over){e.preventDefault();$('newChat').click();return}
 if(!prefsOpen&&e.key==='Escape'){
  if(over===$('rail'))$('hideRail').click();
  else if(showSource)closeLaw()
 }
 if(!prefsOpen&&over&&e.key==='Tab'){
  const items=Array.from(over.querySelectorAll('button:not(:disabled),input,[tabindex="0"]'));
  const pos=items.indexOf(document.activeElement);
  if(pos<0||pos===0&&e.shiftKey||pos===items.length-1&&!e.shiftKey){e.preventDefault();items[e.shiftKey?items.length-1:0].focus()}
 }
 if(e.key==='F6'){
  e.preventDefault();
  const ids=prefsOpen?['settingSearch','heading','discard']:over?[over===$('rail')?'find':'closeSource']:['find','messages','question','closeSource'];
  const items=ids.map($).filter(el=>el.getClientRects().length);
  const idx=items.findIndex(el=>el===document.activeElement||
  (el.id==='find'&&$('rail').contains(document.activeElement))||
  (el.id==='messages'&&$('messages').contains(document.activeElement))||
  (el.id==='closeSource'&&$('sources').contains(document.activeElement))||
  (el.id==='settingSearch'&&($('catalog').contains(document.activeElement)||document.activeElement===$('back')))||
  (el.id==='heading'&&$('detail').contains(document.activeElement))||
  (el.id==='discard'&&document.querySelector('footer').contains(document.activeElement)));
  const target=items[(idx+(e.shiftKey?-1:1)+items.length)%items.length];
  if(target)target.focus();
 }
});
