#!/usr/bin/env node
// QTE 챌린지 효과음. 기존 qte-challenge-renderer.ts의 Web Audio 음(사인파, 12ms 동안 지수로 커졌다가 길이 끝까지 지수로 줄어듦)을
// 같은 높이·시작·길이·크기로 WAV(44.1kHz, 16비트, 모노)로 만든다.
//
// 사용법: node tools/assets/gen-qte-sounds.js
// 출력: assets/sound/qte_great.wav, qte_success.wav, qte_fail.wav, qte_on.wav
'use strict';
const fs = require('fs');
const path = require('path');

const RATE = 44100;
const FLOOR = 0.0001;

// [높이 Hz, 시작 s, 길이 s, 크기]
const SOUNDS = {
  qte_great: [[880, 0, 0.18, 0.12], [1320, 0.07, 0.24, 0.1]],
  qte_success: [[660, 0, 0.18, 0.09], [880, 0.08, 0.18, 0.07]],
  qte_fail: [[190, 0, 0.24, 0.1]],
  qte_on: [[660, 0, 0.12, 0.07]],
};

function gain(t, dur, vol) {
  // exponentialRampToValueAtTime(vol, 0.012) → exponentialRampToValueAtTime(FLOOR, dur)
  if (t < 0) return 0;
  if (t <= 0.012) return FLOOR * Math.pow(vol / FLOOR, t / 0.012);
  if (t <= dur) return vol * Math.pow(FLOOR / vol, (t - 0.012) / (dur - 0.012));
  return FLOOR;
}

function render(tones) {
  const end = Math.max(...tones.map(([, at, dur]) => at + dur + 0.02));
  const n = Math.ceil(end * RATE);
  const samples = new Float64Array(n);
  for (const [freq, at, dur, vol] of tones) {
    const stop = at + dur + 0.02;
    for (let i = Math.floor(at * RATE); i < n && i / RATE < stop; i += 1) {
      const t = i / RATE - at;
      samples[i] += Math.sin(2 * Math.PI * freq * t) * gain(t, dur, vol);
    }
  }
  const data = Buffer.alloc(n * 2);
  for (let i = 0; i < n; i += 1) {
    data.writeInt16LE(Math.max(-32768, Math.min(32767, Math.round(samples[i] * 32767))), i * 2);
  }
  const header = Buffer.alloc(44);
  header.write('RIFF', 0);
  header.writeUInt32LE(36 + data.length, 4);
  header.write('WAVE', 8);
  header.write('fmt ', 12);
  header.writeUInt32LE(16, 16);
  header.writeUInt16LE(1, 20);
  header.writeUInt16LE(1, 22);
  header.writeUInt32LE(RATE, 24);
  header.writeUInt32LE(RATE * 2, 28);
  header.writeUInt16LE(2, 32);
  header.writeUInt16LE(16, 34);
  header.write('data', 36);
  header.writeUInt32LE(data.length, 40);
  return Buffer.concat([header, data]);
}

const dir = path.resolve(__dirname, '..', '..', 'assets', 'sound');
for (const [name, tones] of Object.entries(SOUNDS)) {
  const file = path.join(dir, `${name}.wav`);
  fs.writeFileSync(file, render(tones));
  console.log(file);
}
