import {button,dialog,el,inputField} from './ui.js';
import {ensureMath,formulaNode,typeset} from './rich.js';

const texSamples = [
  ['分式','\\frac{a}{b}'],['根式','\\sqrt{x}'],['上下标','x_i^{2}'],
  ['向量','\\vec{v}'],['极限','\\lim_{x\\to 0}\\frac{\\sin x}{x}'],
  ['求和','\\sum_{i=1}^{n} x_i'],['积分','\\int_{a}^{b}f(x)\\,dx'],
  ['偏导','\\frac{\\partial f}{\\partial x}'],
  ['矩阵','\\begin{bmatrix}a&b\\\\c&d\\end{bmatrix}'],
  ['分段函数','f(x)=\\begin{cases}x^2&x<0\\\\x&x\\ge 0\\end{cases}'],
  ['化学式','\\ce{2H2 + O2 ->[点燃] 2H2O}'],
  ['单位','9.8\\,\\mathrm{m/s^2}'],
];
const symbols = [
  ['希腊字母','αβγδεζηθικλμνξοπρστυφχψωΓΔΘΛΞΠΣΦΨΩ'],
  ['数学运算','±×÷≈≠≤≥≡∝∞√∑∏∫∬∂∇∆∈∉⊂⊆∩∪∅∀∃∧∨⊥∥∠∴∵'],
  ['科学与单位','ℝℂℕℤℚℏ℃℉°′″‰‱ÅµΩℓ㎡㎥㎜㎝㎏·→←↑↓⇌⇒⇔↔'],
  ['上下标','⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁽⁾₀₁₂₃₄₅₆₇₈₉₊₋₍₎'],
];
export async function formulaDialog(source='',display=false){
  await ensureMath();
  const wrap=el('div','equation-form');
  const modes=el('div','eq-modes');
  const inline=button('行内','quiet'),block=button('独立一行','quiet');
  const input=el('textarea','entry tex-entry');
  input.spellcheck=false;
  input.setAttribute('aria-label','LaTeX 公式');
  input.placeholder='输入 LaTeX，例如  E = mc^2';
  input.value=source;
  const preview=el('div','rich eq-preview');
  const chips=el('div','snippet-list');
  const note=el('div','form-help');
  const update=()=>{
    const n=formulaNode(input.value,display);
    inline.classList.toggle('current',!display);block.classList.toggle('current',display);
    preview.replaceChildren(n);
    const valid=typeset(n);
    note.textContent=valid?'只需输入公式内容，无需美元符号。Ctrl + Enter 确认插入。':n.title;
    note.classList.toggle('invalid',!valid);
    return valid;
  };
  for(const [key,s] of texSamples){
    const b=button(key,'border');
    b.onclick=()=>{
      input.setRangeText(s,input.selectionStart,input.selectionEnd,'end');input.focus();update();
    };
    chips.append(b);
  }
  modes.append(inline,block);
  inline.onclick=()=>{display=false;update();input.focus();};
  block.onclick=()=>{display=true;update();input.focus();};
  input.oninput=update;
  update();
  wrap.append(modes,chips,input,preview,note);
  return dialog({title:'公式编辑器',body:wrap,wide:true,ok:source?'应用公式':'插入公式',focus:input,
    accept:()=>{
      if(!input.value.trim())throw Error('请先输入公式');
      if(!update())throw Error('公式暂时无法排版，请检查语法');
      const node=formulaNode(input.value,display);
      typeset(node,true);
      return node.outerHTML;
    }
  });
}
export function symbolDialog(){
  const box=el('div','symbol-browser');
  return dialog({title:'学术符号',body:box,wide:true,ok:'',cancel:'关闭',setup:({end})=>{
    for(const [title,chars] of symbols){
      const group=el('div','symbols');
      box.append(el('h3','',title),group);
      for(const c of chars){
        const b=button(c,'quiet');
        b.onclick=()=>end(c);
        group.append(b);
      }
    }
  }});
}
export function tableDialog(){
  const body=el('div','table-form');
  const row=el('div','fields');
  const rows=inputField('行数（包含标题行）',3,'number'), cols=inputField('列数',3,'number');
  rows.input.min=1;rows.input.max=60;cols.input.min=1;cols.input.max=16;
  row.append(rows.wrap,cols.wrap);
  const header=el('label','header-opt'), check=el('input');
  check.type='checkbox';check.checked=true;
  header.append(check,'使用标题行');
  body.append(row,header);
  return dialog({title:'插入表格',body,ok:'插入',focus:rows.input,accept:()=>{
    const a=Number(rows.input.value),b=Number(cols.input.value);
    if(!Number.isInteger(a)||!Number.isInteger(b)||a<1||a>60||b<1||b>16)throw Error('行数 1 至 60，列数 1 至 16');
    const table=el('table'), tbody=el('tbody');table.append(tbody);
    for(let i=0;i<a;i++){
      const tr=el('tr');tbody.append(tr);
      for(let j=0;j<b;j++){
        const cell=el(i===0&&check.checked?'th':'td');
        cell.append(el('br'));tr.append(cell);
      }
    }
    return table.outerHTML+'<p><br></p>';
  }});
}
export function markdownDialog(selected=''){
  const box=el('div');
  const area=el('textarea','entry md-entry');
  area.value=selected;
  area.placeholder='可粘贴 Markdown 标题、列表、表格和 $LaTeX$ 公式';
  box.append(area,el('p','form-help','本地图片请通过导入 .md 文件或工具栏的图片按钮加入。'));
  return dialog({title:'插入 Markdown',body:box,wide:true,ok:'排版并插入',focus:area,accept:()=>area.value});
}
