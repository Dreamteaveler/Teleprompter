// A local, unsaved example: reading, inline editing and output work before the first import.
function diagram(){
  const c=document.createElement('canvas');c.width=1000;c.height=440;
  const g=c.getContext('2d');
  g.fillStyle='#f5faf9';g.fillRect(0,0,1000,440);
  g.fillStyle='#c9eeea';g.fillRect(0,200,1000,240);
  function line(x,y,a,b,color,width){
    g.strokeStyle=color;g.lineWidth=width;g.beginPath();g.moveTo(x,y);g.lineTo(a,b);g.stroke();
  }
  line(0,200,1000,200,'#61b8b0',3);
  g.setLineDash([12,12]);line(500,0,500,440,'#657d7e',3);g.setLineDash([]);
  function arrow(x,y,a,b){
    line(x,y,a,b,'#d75222',6);
    const angle=Math.atan2(b-y,a-x);
    for(const side of [-1,1])line(a,b,a-24*Math.cos(angle+side*.47),b-24*Math.sin(angle+side*.47),'#d75222',6);
  }
  arrow(332,32,500,200);arrow(500,200,628,404);
  g.fillStyle='#17423d';g.font='600 31px "Microsoft YaHei"';
  g.fillText('空气',50,75);g.fillText('水',50,282);g.fillText('法线',523,53);
  g.fillText('入射光',163,121);g.fillText('折射光',677,340);
  return c.toDataURL('image/png');
}
export function sample(){
  return {id:null,title:'光的折射与折射率',words:239,progress:0,
    html:'<p>同学们好。把一支铅笔放进水杯里，为什么它看起来像是<mark>折断了</mark>？</p>'+
    '<p>今天我们用光的折射，来解释这个现象。</p>'+
    '<p>光从空气斜射入水中，传播方向会发生改变。我们把垂直于分界面的直线称为<strong>法线</strong>。</p>'+
    '<img src="'+diagram()+'" alt="空气和水的折射示意图">'+
    '<p>图中，光进入水后向法线偏折，折射角小于入射角。</p>'+
    '<p>用 $n_1$ 和 $n_2$ 表示两种介质的折射率。根据折射定律，有</p>'+
    '<p>$$n_1\\sin\\theta_1=n_2\\sin\\theta_2$$</p>'+
    '<p>对于可见光，几种常见介质的折射率约为</p>'+
    '<table><tbody><tr><th>介质</th><th>空气</th><th>水</th><th>玻璃</th></tr>'+
    '<tr><td>折射率 $n$</td><td>1.00</td><td>1.33</td><td>1.50</td></tr></tbody></table>'+
    '<p>当光从水中穿出，进入我们的眼睛，观察者会沿光线的方向反向延伸。</p>'+
    '<p>这时，铅笔在水中的部分看上去就比实际位置浅了一些。</p>'+
    '<p>想一想，如果换一个观察角度，看到的铅笔又会有什么变化？</p>'};
}
