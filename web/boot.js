import {send} from './bridge.js';

import('./app.js').then(app => app.start()).catch(error => {
  const node = document.createElement('section');
  node.className = 'startupError';
  node.textContent = '打开稿库时遇到问题。请关闭后重试。\n' + error.message;
  const close = document.createElement('button');
  close.className = 'ui primary';
  close.textContent = '关闭提词器';
  close.onclick = () => send('quit');
  node.append(close);
  document.body.replaceChildren(node);
  send('failed');
});
