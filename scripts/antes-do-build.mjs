// Antes do build: compila a tela e, no Android, aponta AR/RANLIB para o llvm do NDK.
// O OpenSSL embutido do git procura <triple>-ranlib, que o NDK novo não traz; sem isso
// o clone HTTPS não compila. O caminho do NDK só existe na máquina do build, então o
// .cargo/config.toml é gerado aqui e não vai para o repositório.
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

function acharNdk() {
  for (const nome of ['NDK_HOME', 'ANDROID_NDK_HOME', 'ANDROID_NDK_ROOT']) {
    if (process.env[nome]) return process.env[nome];
  }
  for (const nome of ['ANDROID_HOME', 'ANDROID_SDK_ROOT']) {
    const base = process.env[nome];
    if (!base) continue;
    const pasta = join(base, 'ndk');
    if (existsSync(pasta)) {
      const versoes = readdirSync(pasta).sort();
      if (versoes.length) return join(pasta, versoes[versoes.length - 1]);
    }
  }
  return null;
}

const ndk = acharNdk();
if (ndk) {
  const host = process.platform === 'win32' ? 'windows-x86_64' : process.platform === 'darwin' ? 'darwin-x86_64' : 'linux-x86_64';
  const bin = join(ndk, 'toolchains', 'llvm', 'prebuilt', host, 'bin');
  const ext = process.platform === 'win32' ? '.exe' : '';
  const linhas = ['[env]'];
  for (const triple of ['aarch64_linux_android', 'armv7_linux_androideabi', 'i686_linux_android', 'x86_64_linux_android']) {
    linhas.push(`AR_${triple} = { value = ${JSON.stringify(join(bin, `llvm-ar${ext}`))}, force = true }`);
    linhas.push(`RANLIB_${triple} = { value = ${JSON.stringify(join(bin, `llvm-ranlib${ext}`))}, force = true }`);
  }
  linhas.push(`ANDROID_NDK_HOME = { value = ${JSON.stringify(ndk)}, force = true }`);
  linhas.push(`ANDROID_NDK_ROOT = { value = ${JSON.stringify(ndk)}, force = true }`);
  mkdirSync('.cargo', { recursive: true });
  writeFileSync(join('.cargo', 'config.toml'), linhas.join('\n') + '\n');
  console.log(`[antes-do-build] AR/RANLIB do NDK em ${bin}`);
}

const npm = process.platform === 'win32' ? 'npm.cmd' : 'npm';
const r = spawnSync(npm, ['run', 'build'], { stdio: 'inherit', shell: process.platform === 'win32' });
process.exit(r.status ?? 1);
