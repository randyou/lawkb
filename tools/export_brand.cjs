// 只从可编辑 SVG 导出，无网络依赖。复现命令见 docs/design/brand/README.md。
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright-core');
const repo = path.resolve(__dirname, '..');
const root = path.join(repo,'assets/brand');
const sheet = path.join(repo,'docs/design/brand');
const write = (file, data) => {
  fs.mkdirSync(path.dirname(file),{recursive:true});
  fs.writeFileSync(file,data);
};
const output = (name, data) => write(path.join(root,name),data);
const read = name => fs.readFileSync(path.join(root,name),'utf8');
const paths = name => read(name).match(/<path\b[^>]*\/>/g).join('\n  ');
const mark = paths('mark.svg');
const name = paths('wordmark.svg');
const green = '#126452', ink = '#1D2B29';
const svg = (w,h,s,attr='') => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" role="img" aria-label="LawKB"${attr}>
  ${s}
</svg>
`;
function lockup(x, y, scale, content, color='currentColor') {
  return `<g transform="translate(${x} ${y}) scale(${scale})" fill="${color}">${content}</g>`;
}
const horizontal = (color, inkAttr='') => svg(368,80,
  lockup(0,0,1,mark,color)+'\n  '+lockup(118,10,1,name),inkAttr);
for (const [suffix,color] of [['green',green],['reverse','#fff']]){
  output('mark-'+suffix+'.svg',svg(96,80,mark,` fill="${color}"`));
}
output('logo.svg',horizontal(green,` color="${ink}"`));
output('logo-mono.svg',horizontal('currentColor'));
output('logo-reverse.svg',horizontal('#fff',' color="#fff"'));
for(const [suffix,book,text] of [['',green,ink],['-reverse','#fff','#fff']]){
  output('logo-stacked'+suffix+'.svg',svg(180,144,lockup(42,0,1,mark,book)+'\n  '+lockup(0,100,0.72,name,text)));
  output('logo-compact'+suffix+'.svg',svg(348,70,lockup(0,0,0.875,mark,book)+'\n  '+lockup(98,5,1,name,text)));
}
const tile = (r, color) => svg(128,128,`<rect width="128" height="128" rx="${r}" fill="${color}"/>\n  `+lockup(16,24,1,mark,'#fff'));
const appIcon=tile(28,green);
output('app-icon.svg',appIcon);
write(path.join(repo,'release/lawkb.svg'),appIcon);
const small=read('app-icon-small.svg');
const sizes=[16,20,24,32,40,48,64,96,128,256,512,1024];
function ico(images) {
  const dir=Buffer.alloc(6+16*images.length);
  dir.writeUInt16LE(1,2);
  dir.writeUInt16LE(images.length,4);
  let offset=dir.length;
  images.forEach(([n,data],i)=>{
    const j=6+i*16;
    dir[j]=dir[j+1]=n===256?0:n;
    dir.writeUInt16LE(1,j+4);
    dir.writeUInt16LE(32,j+6);
    dir.writeUInt32LE(data.length,j+8);
    dir.writeUInt32LE(offset,j+12);
    offset+=data.length;
  });
  return Buffer.concat([dir,...images.map(entry=>entry[1])]);
}
function chunk(type,body) {
  const header=Buffer.alloc(8);
  header.write(type,0,'ascii');
  header.writeUInt32BE(body.length+8,4);
  return Buffer.concat([header,body]);
}
async function build() {
  const browser=await chromium.launch({
    ...(process.env.BROWSER_PATH?{executablePath:process.env.BROWSER_PATH}:{channel:'msedge'}),
    headless:true,args:['--no-first-run','--disable-gpu']
  });
  try {
    const page=await browser.newPage({viewport:{width:1920,height:1600},deviceScaleFactor:1});
    page.setDefaultTimeout(5000);
    // Chromium 直接栅格化矢量源，每一档独立渲染，避免缩放已有位图。
    async function render(source,width,height=width) {
      const base64=await page.evaluate(async ({source,width,height})=>{
        const img=new Image();
        const body=source.replace('<svg ',`<svg width="${width}" height="${height}" `);
        img.src=URL.createObjectURL(new Blob([body],{type:'image/svg+xml'}));
        await img.decode();
        const canvas=document.createElement('canvas');
        canvas.width=width;canvas.height=height;
        canvas.getContext('2d').drawImage(img,0,0);
        URL.revokeObjectURL(img.src);
        return canvas.toDataURL().split(',')[1];
      },{source,width,height});
      return Buffer.from(base64,'base64');
    }
    const png=new Map();
    for(const n of sizes){
      const data=await render(n<=24?small:appIcon,n);
      png.set(n,data);
      output(`png/lawkb-${n}.png`,data);
    }
    output('lawkb.ico',ico([...png].filter(([n])=>n<=256)));
    output('favicon.ico',ico([16,32,48].map(n=>[n,png.get(n)])));
    output('favicon-32.png',png.get(32));
    output('apple-touch-icon.png',await render(tile(0,green),180));
    output('apple-source-1024.png',await render(tile(0,green),1024));
    const types={icp4:16,icp5:32,icp6:64,ic07:128,ic08:256,ic09:512,ic10:1024,ic11:32,ic12:64,ic13:256,ic14:512};
    const blocks=Object.entries(types).map(([type,size])=>chunk(type,png.get(size)));
    output('lawkb.icns',chunk('icns',Buffer.concat(blocks)));
    for(const id of ['logo','logo-reverse'])output(id+'.png',await render(read(id+'.svg'),1472,320));
    for(const id of ['mark-green','mark-reverse'])output(id+'.png',await render(read(id+'.svg'),768,640));
    const social=svg(1200,630,'<rect width="1200" height="630" fill="#F4F7F5"/>'+
      lockup(186,225,2.25,lockup(0,0,1,mark,green)+lockup(118,10,1,name,ink)));
    output('og-image.png',await render(social,1200,630));
    await page.goto(pathToFileURL(path.join(sheet,'index.html')).href);
    await page.evaluate(()=>Promise.all([document.fonts.ready,...Array.from(document.images,img=>img.decode())]));
    await page.locator('#sheet').screenshot({path:path.join(sheet,'brand-sheet.png')});
    console.log('Brand images ready. Edge/Chromium',browser.version());
  } finally {await browser.close()}
}
build().catch(e=>{console.error(e.message);process.exitCode=1});
