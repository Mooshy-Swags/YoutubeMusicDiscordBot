const fs = require('fs');
const path = require('path');

const source = path.resolve(__dirname, '..', 'client', 'dist');
const target = path.resolve(__dirname, 'renderer');

if (!fs.existsSync(source)) {
  console.error('client/dist not found. Build the client first: cd client && npm run build');
  process.exit(1);
}
fs.rmSync(target, { recursive: true, force: true });
fs.cpSync(source, target, { recursive: true });
console.log(`Copied ${source} -> ${target}`);
