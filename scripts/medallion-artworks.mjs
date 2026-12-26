// Bespoke Victorian painted-enamel SVG artworks for Silver Palace collectible medallions.
// Any itemId with a raster source in scripts/medallion-sources/<itemId>.(jpg|png|webp)
// (e.g. Nano Banana generated artwork) automatically takes precedence in build-medallions.mjs.

function wrapSvg(glowHex, glowOpacity, body, extraDefs = '') {
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="512" height="512">
  <defs>
    <radialGradient id="bgBase" cx="50%" cy="48%" r="54%">
      <stop offset="0%" stop-color="${glowHex}" stop-opacity="${glowOpacity}"/>
      <stop offset="48%" stop-color="#172133" stop-opacity="0.96"/>
      <stop offset="86%" stop-color="#0f1523"/>
      <stop offset="100%" stop-color="#0d1320"/>
    </radialGradient>
    <linearGradient id="goldV" x1="15%" y1="5%" x2="85%" y2="95%">
      <stop offset="0%" stop-color="#fff2c9"/>
      <stop offset="28%" stop-color="#e8be6b"/>
      <stop offset="68%" stop-color="#b27e32"/>
      <stop offset="100%" stop-color="#6b4514"/>
    </linearGradient>
    <linearGradient id="goldWarm" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="#ffeab0"/>
      <stop offset="50%" stop-color="#d89d42"/>
      <stop offset="100%" stop-color="#7c4d16"/>
    </linearGradient>
    <linearGradient id="silverV" x1="15%" y1="5%" x2="85%" y2="95%">
      <stop offset="0%" stop-color="#ffffff"/>
      <stop offset="28%" stop-color="#d2e0ef"/>
      <stop offset="68%" stop-color="#859bb5"/>
      <stop offset="100%" stop-color="#3c4b5f"/>
    </linearGradient>
    <linearGradient id="ironV" x1="15%" y1="5%" x2="85%" y2="95%">
      <stop offset="0%" stop-color="#8795a8"/>
      <stop offset="35%" stop-color="#4e5a6d"/>
      <stop offset="75%" stop-color="#293140"/>
      <stop offset="100%" stop-color="#141923"/>
    </linearGradient>
    <linearGradient id="copperV" x1="15%" y1="5%" x2="85%" y2="95%">
      <stop offset="0%" stop-color="#ffd2a6"/>
      <stop offset="35%" stop-color="#d68044"/>
      <stop offset="75%" stop-color="#8f451c"/>
      <stop offset="100%" stop-color="#4a200a"/>
    </linearGradient>
    <linearGradient id="crimsonV" x1="20%" y1="5%" x2="80%" y2="95%">
      <stop offset="0%" stop-color="#ff7a84"/>
      <stop offset="30%" stop-color="#d42c3c"/>
      <stop offset="72%" stop-color="#871422"/>
      <stop offset="100%" stop-color="#470711"/>
    </linearGradient>
    <linearGradient id="woodV" x1="15%" y1="5%" x2="85%" y2="95%">
      <stop offset="0%" stop-color="#c98c57"/>
      <stop offset="40%" stop-color="#8a522a"/>
      <stop offset="80%" stop-color="#542d14"/>
      <stop offset="100%" stop-color="#30180a"/>
    </linearGradient>
    <linearGradient id="parchmentV" x1="10%" y1="5%" x2="90%" y2="95%">
      <stop offset="0%" stop-color="#fff9e6"/>
      <stop offset="42%" stop-color="#f0d9a7"/>
      <stop offset="80%" stop-color="#c69e5d"/>
      <stop offset="100%" stop-color="#856230"/>
    </linearGradient>
    <radialGradient id="cyanOrb" cx="38%" cy="34%" r="65%">
      <stop offset="0%" stop-color="#ffffff"/>
      <stop offset="32%" stop-color="#9cf7ff"/>
      <stop offset="68%" stop-color="#2bb2e3"/>
      <stop offset="100%" stop-color="#104973"/>
    </radialGradient>
    <radialGradient id="emeraldOrb" cx="38%" cy="34%" r="65%">
      <stop offset="0%" stop-color="#f2ffed"/>
      <stop offset="35%" stop-color="#8af0ab"/>
      <stop offset="72%" stop-color="#2a9460"/>
      <stop offset="100%" stop-color="#0f3d29"/>
    </radialGradient>
    <radialGradient id="amethystOrb" cx="38%" cy="34%" r="65%">
      <stop offset="0%" stop-color="#fcf0ff"/>
      <stop offset="35%" stop-color="#d193ff"/>
      <stop offset="72%" stop-color="#763db3"/>
      <stop offset="100%" stop-color="#2c124d"/>
    </radialGradient>
    <radialGradient id="amberOrb" cx="40%" cy="35%" r="65%">
      <stop offset="0%" stop-color="#fffbe0"/>
      <stop offset="38%" stop-color="#ffd570"/>
      <stop offset="75%" stop-color="#d68224"/>
      <stop offset="100%" stop-color="#69330a"/>
    </radialGradient>
    <filter id="objShadow" x="-25%" y="-25%" width="150%" height="150%">
      <feDropShadow dx="0" dy="7" stdDeviation="8" flood-color="#03050a" flood-opacity="0.78"/>
    </filter>
    <filter id="softGlow" x="-40%" y="-40%" width="180%" height="180%">
      <feGaussianBlur stdDeviation="5.5" result="b"/>
      <feMerge><feMergeNode in="b"/><feMergeNode in="SourceGraphic"/></feMerge>
    </filter>
    ${extraDefs}
  </defs>
  <rect width="256" height="256" fill="#0d1320"/>
  <rect width="256" height="256" fill="url(#bgBase)"/>
  ${body}
</svg>`;
}

export const BESPOKE_SVG_ARTWORKS = {
  // 1. 邮筒 (British Victorian Royal-Crimson Pillar Postbox)
  MailBox: wrapSvg('#8a4b2a', '0.52', `
    <g filter="url(#objShadow)">
      <!-- Plinth base -->
      <path d="M84 206 C84 198 172 198 172 206 L176 218 C176 226 80 226 80 218 Z" fill="url(#ironV)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <!-- Main crimson pillar cylinder -->
      <path d="M90 96 L166 96 L166 206 C166 214 90 214 90 206 Z" fill="url(#crimsonV)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <!-- Cylindrical specular highlight & shadow -->
      <path d="M101 102 L114 102 L114 204 L101 204 Z" fill="#ffabb2" opacity="0.28"/>
      <path d="M148 102 L162 102 L162 204 L148 204 Z" fill="#2e0409" opacity="0.45"/>
      <!-- Ornate brass collar & neck band -->
      <rect x="82" y="88" width="92" height="14" rx="6" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4.5"/>
      <!-- Fluted Victorian dome cap -->
      <path d="M84 89 C84 52 172 52 172 89 Z" fill="url(#crimsonV)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <path d="M104 86 C106 64 118 58 126 56" fill="none" stroke="#ffadb4" stroke-width="4" stroke-linecap="round" opacity="0.45"/>
      <!-- Top brass finial knob -->
      <circle cx="128" cy="48" r="11" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4.5"/>
      <circle cx="125" cy="45" r="3" fill="#fff8de" opacity="0.85"/>
      <!-- Mail slot hood & cream wax-sealed envelope peeking out -->
      <rect x="100" y="114" width="56" height="15" rx="5" fill="#161018" stroke="url(#goldV)" stroke-width="3.5"/>
      <path d="M109 121 L147 121 L153 139 L103 139 Z" fill="url(#parchmentV)" stroke="#0b0f18" stroke-width="3.5" stroke-linejoin="round"/>
      <path d="M109 122 L128 133 L147 122" fill="none" stroke="#b38c4d" stroke-width="2.5"/>
      <circle cx="128" cy="133" r="5" fill="#d92b3a" stroke="#0b0f18" stroke-width="2"/>
      <!-- Decorative royal crest plaque -->
      <path d="M111 156 L145 156 L145 184 C145 193 128 198 128 198 C128 198 111 193 111 184 Z" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4" stroke-linejoin="round"/>
      <path d="M128 164 L135 175 L128 186 L121 175 Z" fill="#8f1524" stroke="#0b0f18" stroke-width="2.2"/>
    </g>
    <circle cx="72" cy="76" r="2.2" fill="#ffe6a8" opacity="0.75"/>
    <circle cx="186" cy="108" r="1.8" fill="#ffe6a8" opacity="0.65"/>
  `),

  // 2. 集群噩梦 (Eldritch Victorian Crimson-Violet Crescent Eye)
  explore_nightmare: wrapSvg('#7a1c42', '0.68', `
    <g filter="url(#softGlow)" opacity="0.8">
      <circle cx="128" cy="128" r="68" fill="none" stroke="#c92e64" stroke-width="7" opacity="0.48"/>
    </g>
    <g filter="url(#objShadow)">
      <!-- Swirling gothic silver-obsidian crescent wings -->
      <path d="M44 106 C32 138 48 188 94 206 C76 184 74 156 84 134 C68 128 54 118 44 106 Z" fill="url(#silverV)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <path d="M212 106 C224 138 208 188 162 206 C180 184 182 156 172 134 C188 128 202 118 212 106 Z" fill="url(#silverV)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <!-- Upper gothic crown filigree -->
      <path d="M78 88 L104 62 L128 40 L152 62 L178 88 L152 78 L128 66 L104 78 Z" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4.5" stroke-linejoin="round"/>
      <path d="M98 184 L128 216 L158 184 L128 194 Z" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4.5" stroke-linejoin="round"/>
      <!-- Almond eye socket rimmed in antique silver -->
      <path d="M46 128 C74 82 182 82 210 128 C182 174 74 174 46 128 Z" fill="#1e0b1a" stroke="url(#silverV)" stroke-width="6" stroke-linejoin="round"/>
      <!-- Haunting twilight-rose glowing sclera (no harsh stark white) -->
      <path d="M62 128 C86 96 170 96 194 128 C170 160 86 160 62 128 Z" fill="#cfa6c4" stroke="#0b0f18" stroke-width="3.5"/>
      <!-- Glowing fiery crimson-magenta eldritch iris -->
      <circle cx="128" cy="128" r="32" fill="url(#crimsonV)" stroke="#0b0f18" stroke-width="4.5"/>
      <circle cx="128" cy="128" r="22" fill="#ff3868" opacity="0.72" filter="url(#softGlow)"/>
      <!-- Sharp slit pupil & bright amber inner ring -->
      <circle cx="128" cy="128" r="15" fill="none" stroke="#ffbd73" stroke-width="2.5" opacity="0.8"/>
      <path d="M128 102 C136 118 136 138 128 154 C120 138 120 118 128 102 Z" fill="#0c050d"/>
      <circle cx="116" cy="116" r="6.5" fill="#fff5fa" opacity="0.92"/>
      <circle cx="139" cy="138" r="3.5" fill="#ffc4d6" opacity="0.85"/>
    </g>
  `),

  // 3. 侵蚀之潮 (Corrupted Crimson-Obsidian Crystal Fissure & Jagged Surge Vortex)
  explore_erosion: wrapSvg('#961b2e', '0.7', `
    <g filter="url(#softGlow)" opacity="0.82">
      <path d="M48 164 C66 206 184 218 208 156" fill="none" stroke="#ff3850" stroke-width="8" stroke-linecap="round"/>
    </g>
    <g filter="url(#objShadow)">
      <!-- Swirling dark-crimson & obsidian vortex rings at base -->
      <path d="M40 156 C52 198 118 220 174 204 C208 194 220 162 206 134 C194 162 162 182 122 180 C84 178 58 162 40 156 Z" fill="url(#crimsonV)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <!-- Three sharp sculpted dark-obsidian & ruby crystal spires -->
      <polygon points="74,90 100,118 94,174 62,162 54,122" fill="url(#ironV)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <polygon points="184,78 204,116 190,170 156,164 162,108" fill="url(#ironV)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <!-- Dominant central fractured obsidian-ruby monolith -->
      <polygon points="128,32 166,86 154,180 102,180 90,86" fill="url(#ironV)" stroke="#0b0f18" stroke-width="5.5" stroke-linejoin="round"/>
      <!-- Faceted ruby crystal planes -->
      <polygon points="128,32 166,86 128,118" fill="#5e1624" opacity="0.72"/>
      <polygon points="128,32 90,86 128,118" fill="#8f293c" opacity="0.5"/>
      <!-- Molten glowing scarlet fissure cracks -->
      <path d="M128 46 L118 94 L138 128 L124 172 M118 94 L148 106 M76 106 L82 154 M182 96 L174 152" fill="none" stroke="#ff4f64" stroke-width="5.5" stroke-linecap="round" stroke-linejoin="round" filter="url(#softGlow)"/>
      <path d="M128 46 L118 94 L138 128 L124 172" fill="none" stroke="#ffe0e4" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>
      <!-- Foreground jagged crimson energy wave crest -->
      <path d="M48 158 C78 138 106 156 130 166 C158 178 188 164 206 142 C202 178 168 198 124 196 C82 194 56 178 48 158 Z" fill="url(#crimsonV)" stroke="#0b0f18" stroke-width="4.5" stroke-linejoin="round"/>
      <path d="M62 156 C86 144 108 154 128 164" fill="none" stroke="#ffb8c2" stroke-width="3.5" stroke-linecap="round" opacity="0.85"/>
    </g>
    <circle cx="60" cy="70" r="4" fill="#ff6678" filter="url(#softGlow)"/>
    <circle cx="198" cy="66" r="3.5" fill="#ff6678" filter="url(#softGlow)"/>
  `),

  // 4. 调查可疑区域 (Victorian Brass Detective Magnifying Glass + Clue Spark)
  explore_suspect: wrapSvg('#4a3c8c', '0.58', `
    <g filter="url(#objShadow)">
      <!-- Turned dark mahogany & brass handle -->
      <path d="M150 156 L166 140 L212 186 C218 192 218 202 212 208 C206 214 196 214 190 208 L144 162 Z" fill="url(#woodV)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <path d="M144 162 L166 140 L176 150 L154 172 Z" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4"/>
      <circle cx="204" cy="200" r="8" fill="url(#goldV)" stroke="#0b0f18" stroke-width="3.5"/>
      <!-- Ornate brass magnifying bezel -->
      <circle cx="114" cy="112" r="64" fill="url(#goldV)" stroke="#0b0f18" stroke-width="5.5"/>
      <circle cx="114" cy="112" r="51" fill="url(#amethystOrb)" stroke="#0b0f18" stroke-width="4"/>
      <!-- Luminous mystic lens interior & clue sparkle -->
      <circle cx="114" cy="112" r="46" fill="#1c1638" opacity="0.45"/>
      <!-- Glowing 4-point detective deduction star inside lens -->
      <path d="M114 76 L122 104 L150 112 L122 120 L114 148 L106 120 L78 112 L106 104 Z" fill="#fff3c4" stroke="#45277a" stroke-width="2.5" filter="url(#softGlow)"/>
      <!-- Curved glass reflection highlight -->
      <path d="M78 96 C84 78 102 70 120 72" fill="none" stroke="#ffffff" stroke-width="6" stroke-linecap="round" opacity="0.65"/>
      <circle cx="80" cy="108" r="3.5" fill="#ffffff" opacity="0.7"/>
      <!-- Filigree rivet accents on brass ring -->
      <circle cx="114" cy="54" r="3" fill="#fff6d6"/>
      <circle cx="56" cy="112" r="3" fill="#fff6d6"/>
    </g>
  `),

  // 5. 迷失包裹 (Isometric Victorian Kraft Parcel + Hemp Twine + Crimson Wax Seal)
  explore_LostPackage: wrapSvg('#594c96', '0.52', `
    <g filter="url(#objShadow)">
      <!-- Isometric 3D parcel faces -->
      <!-- Top face -->
      <polygon points="128,54 206,92 128,132 50,92" fill="url(#parchmentV)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <!-- Left face -->
      <polygon points="50,92 128,132 128,208 50,168" fill="#c2955d" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <!-- Right face -->
      <polygon points="206,92 128,132 128,208 206,168" fill="#8f6336" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <!-- Corner leather protectors -->
      <polygon points="50,152 66,160 66,176 50,168" fill="#5e391b" stroke="#0b0f18" stroke-width="3"/>
      <polygon points="206,152 190,160 190,176 206,168" fill="#472811" stroke="#0b0f18" stroke-width="3"/>
      <!-- Crisscross hemp twine straps -->
      <path d="M89,73 L167,112 L167,188" fill="none" stroke="#f5e3ba" stroke-width="8" stroke-linejoin="round"/>
      <path d="M89,73 L167,112 L167,188" fill="none" stroke="#5c3e1e" stroke-width="2" stroke-dasharray="6 5"/>
      <path d="M167,73 L89,112 L89,188" fill="none" stroke="#f5e3ba" stroke-width="8" stroke-linejoin="round"/>
      <path d="M167,73 L89,112 L89,188" fill="none" stroke="#5c3e1e" stroke-width="2" stroke-dasharray="6 5"/>
      <!-- Parcel twine bow loops -->
      <path d="M128 92 C104 68 88 86 112 96 M128 92 C152 68 168 86 144 96" fill="none" stroke="#ffecc4" stroke-width="6.5" stroke-linecap="round"/>
      <!-- Glowing crimson wax seal stamp at knot -->
      <circle cx="128" cy="94" r="16" fill="url(#crimsonV)" stroke="#0b0f18" stroke-width="4"/>
      <circle cx="128" cy="94" r="9.5" fill="none" stroke="#ff9ea6" stroke-width="2" opacity="0.7"/>
      <!-- Dangling brass luggage tag on front-left -->
      <path d="M114 144 L142 158 L138 182 L110 168 Z" fill="url(#goldV)" stroke="#0b0f18" stroke-width="3.5" stroke-linejoin="round"/>
      <circle cx="127" cy="155" r="2.8" fill="#2e1b0a"/>
    </g>
  `),

  // 6. 坊间流言 (Ivory Parchment Speech Scroll + Gilded Feather Quill)
  explore_rumor: wrapSvg('#3e5a96', '0.56', `
    <g filter="url(#objShadow)">
      <!-- Ornate antique parchment speech bubble -->
      <path d="M56 76 C56 58 76 48 122 48 C168 48 192 60 192 86 L192 142 C192 166 168 178 122 178 L98 178 L66 204 L74 176 C60 168 56 156 56 142 Z" fill="url(#parchmentV)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <!-- Inner gilded frame accent -->
      <path d="M68 82 C68 68 84 60 122 60 C160 60 179 69 179 88 L179 138 C179 156 160 166 122 166 L94 166" fill="none" stroke="#b88d48" stroke-width="2.5" opacity="0.75"/>
      <!-- Stylized whisper ink lines -->
      <rect x="82" y="88" width="66" height="8" rx="4" fill="#5e4425" opacity="0.82"/>
      <rect x="82" y="110" width="80" height="8" rx="4" fill="#5e4425" opacity="0.72"/>
      <rect x="82" y="132" width="48" height="8" rx="4" fill="#5e4425" opacity="0.65"/>
      <!-- Gilded twilight-blue Victorian feather quill -->
      <path d="M214 52 C188 56 162 84 146 126 L132 164 L166 148 C198 124 214 86 214 52 Z" fill="url(#cyanOrb)" stroke="#0b0f18" stroke-width="4.5" stroke-linejoin="round"/>
      <path d="M208 58 C184 86 162 118 136 160" fill="none" stroke="#fff4cc" stroke-width="3.5" stroke-linecap="round"/>
      <!-- Gold nib -->
      <polygon points="132,164 148,154 142,146" fill="url(#goldV)" stroke="#0b0f18" stroke-width="3"/>
    </g>
    <circle cx="198" cy="176" r="3" fill="#9cd0ff" opacity="0.85"/>
    <circle cx="182" cy="190" r="2" fill="#ffe6a8" opacity="0.75"/>
  `),

  // 7. 墙壁上的游戏 (Antique Brass-and-Mahogany Mechanical Sliding Puzzle Plaque)
  explore_wallgame: wrapSvg('#1d667d', '0.56', `
    <g filter="url(#objShadow)">
      <!-- Ornate beveled Victorian wood & brass board -->
      <rect x="46" y="46" width="164" height="164" rx="18" fill="url(#woodV)" stroke="#0b0f18" stroke-width="5.5"/>
      <rect x="56" y="56" width="144" height="144" rx="12" fill="#151d2b" stroke="url(#goldV)" stroke-width="5"/>
      <!-- Brass corner brackets -->
      <circle cx="62" cy="62" r="4.5" fill="#fff0c2"/>
      <circle cx="194" cy="62" r="4.5" fill="#fff0c2"/>
      <circle cx="62" cy="194" r="4.5" fill="#fff0c2"/>
      <circle cx="194" cy="194" r="4.5" fill="#fff0c2"/>
      <!-- Sliding enamel tiles (with one open recessed slot showing brass gears) -->
      <rect x="66" y="66" width="38" height="38" rx="6" fill="url(#cyanOrb)" stroke="#0b0f18" stroke-width="3.5"/>
      <rect x="109" y="66" width="38" height="38" rx="6" fill="url(#goldV)" stroke="#0b0f18" stroke-width="3.5"/>
      <rect x="152" y="66" width="38" height="38" rx="6" fill="url(#cyanOrb)" stroke="#0b0f18" stroke-width="3.5"/>
      <rect x="66" y="109" width="38" height="38" rx="6" fill="url(#goldV)" stroke="#0b0f18" stroke-width="3.5"/>
      <rect x="109" y="109" width="38" height="38" rx="6" fill="url(#cyanOrb)" stroke="#0b0f18" stroke-width="3.5"/>
      <!-- Open slot with recessed brass gear -->
      <circle cx="171" cy="128" r="13" fill="none" stroke="#c99846" stroke-width="4" stroke-dasharray="5 3"/>
      <circle cx="171" cy="128" r="5" fill="#e8be6b"/>
      <rect x="66" y="152" width="38" height="38" rx="6" fill="url(#cyanOrb)" stroke="#0b0f18" stroke-width="3.5"/>
      <rect x="109" y="152" width="38" height="38" rx="6" fill="url(#goldV)" stroke="#0b0f18" stroke-width="3.5"/>
      <rect x="152" y="152" width="38" height="38" rx="6" fill="url(#silverV)" stroke="#0b0f18" stroke-width="3.5"/>
      <!-- Crisp luminous diamond runes on cyan tiles -->
      <path d="M85 77 L93 85 L85 93 L77 85 Z" fill="#ffffff" opacity="0.9"/>
      <path d="M128 120 L136 128 L128 136 L120 128 Z" fill="#ffffff" opacity="0.95"/>
      <path d="M171 77 L179 85 L171 93 L163 85 Z" fill="#ffffff" opacity="0.9"/>
      <path d="M85 163 L93 171 L85 179 L77 171 Z" fill="#ffffff" opacity="0.9"/>
    </g>
  `),

  // 8. 校准故障灯具 (Ornate Victorian Brass Streetlamp Lantern with Calibrating Beams)
  explore_calibrate: wrapSvg('#1f7870', '0.6', `
    <g filter="url(#softGlow)" opacity="0.85">
      <line x1="128" y1="30" x2="128" y2="50" stroke="#99ffe8" stroke-width="5" stroke-linecap="round"/>
      <line x1="56" y1="74" x2="74" y2="86" stroke="#99ffe8" stroke-width="5" stroke-linecap="round"/>
      <line x1="200" y1="74" x2="182" y2="86" stroke="#99ffe8" stroke-width="5" stroke-linecap="round"/>
      <line x1="42" y1="126" x2="64" y2="126" stroke="#99ffe8" stroke-width="5" stroke-linecap="round"/>
      <line x1="214" y1="126" x2="192" y2="126" stroke="#99ffe8" stroke-width="5" stroke-linecap="round"/>
    </g>
    <g filter="url(#objShadow)">
      <!-- Lantern glass body glowing warm turquoise-gold -->
      <path d="M86 92 L170 92 L158 176 L98 176 Z" fill="url(#cyanOrb)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <!-- Glowing Edison arcane filament core -->
      <ellipse cx="128" cy="134" rx="22" ry="30" fill="url(#amberOrb)" filter="url(#softGlow)"/>
      <path d="M120 144 C120 118 136 118 136 144" fill="none" stroke="#ffffff" stroke-width="4" stroke-linecap="round"/>
      <!-- Brass vertical lantern ribs -->
      <line x1="108" y1="92" x2="112" y2="176" stroke="url(#goldV)" stroke-width="5"/>
      <line x1="148" y1="92" x2="144" y2="176" stroke="url(#goldV)" stroke-width="5"/>
      <!-- Ornate tiered Victorian lantern roof -->
      <path d="M74 92 L128 54 L182 92 Z" fill="url(#goldV)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <circle cx="128" cy="50" r="8" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4"/>
      <!-- Pedestal base -->
      <path d="M88 176 L168 176 L158 196 L98 196 Z" fill="url(#goldV)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <rect x="108" y="196" width="40" height="16" rx="5" fill="url(#ironV)" stroke="#0b0f18" stroke-width="4.5"/>
    </g>
  `),

  // 9. 关闭故障电网 (Steampunk High-Voltage Copper Tesla Coil + Crackling Lightning)
  explore_grid: wrapSvg('#1d5e94', '0.62', `
    <g filter="url(#objShadow)">
      <!-- Heavy iron pedestal base -->
      <path d="M78 194 L178 194 L188 214 L68 214 Z" fill="url(#ironV)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <!-- Copper coil column -->
      <rect x="104" y="92" width="48" height="104" rx="8" fill="url(#copperV)" stroke="#0b0f18" stroke-width="5"/>
      <!-- Ceramic & brass high-voltage insulator rings -->
      <rect x="86" y="106" width="84" height="16" rx="8" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4.5"/>
      <rect x="82" y="136" width="92" height="16" rx="8" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4.5"/>
      <rect x="86" y="166" width="84" height="16" rx="8" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4.5"/>
      <!-- Top brass toroid sphere -->
      <ellipse cx="128" cy="78" rx="38" ry="20" fill="url(#silverV)" stroke="#0b0f18" stroke-width="5"/>
      <ellipse cx="128" cy="74" rx="22" ry="9" fill="#ffffff" opacity="0.45"/>
    </g>
    <!-- Crackling electric-cyan lightning arcs -->
    <g filter="url(#softGlow)">
      <path d="M90 76 L58 58 L72 94 L46 116" fill="none" stroke="#9ef7ff" stroke-width="6.5" stroke-linecap="round" stroke-linejoin="round"/>
      <path d="M166 76 L198 56 L184 96 L210 120" fill="none" stroke="#9ef7ff" stroke-width="6.5" stroke-linecap="round" stroke-linejoin="round"/>
      <path d="M128 56 L118 36 L138 38 L128 24" fill="none" stroke="#ffffff" stroke-width="5" stroke-linecap="round" stroke-linejoin="round"/>
    </g>
  `),

  // 10. 打开误锁电门 (Steampunk Ornate Brass Padlock + Glowing Emerald-Teal Circuit Keyhole)
  explore_doorlock: wrapSvg('#1d6e54', '0.58', `
    <g filter="url(#objShadow)">
      <!-- Thick arched steel shackle -->
      <path d="M88 112 L88 82 C88 54 168 54 168 82 L168 112" fill="none" stroke="#0b0f18" stroke-width="24" stroke-linecap="round"/>
      <path d="M88 112 L88 82 C88 54 168 54 168 82 L168 112" fill="none" stroke="url(#silverV)" stroke-width="14" stroke-linecap="round"/>
      <!-- Ornate brass Victorian lock shield body -->
      <path d="M68 110 L188 110 L188 168 C188 198 156 212 128 214 C100 212 68 198 68 168 Z" fill="url(#goldV)" stroke="#0b0f18" stroke-width="5.5" stroke-linejoin="round"/>
      <!-- Recessed dark enamel face plate -->
      <path d="M82 122 L174 122 L174 166 C174 188 150 198 128 200 C106 198 82 188 82 166 Z" fill="#152429" stroke="#5e3e15" stroke-width="3.5"/>
      <!-- Corner brass rivets -->
      <circle cx="77" cy="119" r="3.5" fill="#fff5cc"/>
      <circle cx="179" cy="119" r="3.5" fill="#fff5cc"/>
      <!-- Glowing emerald-teal keyhole -->
      <g filter="url(#softGlow)">
        <circle cx="128" cy="148" r="14" fill="url(#emeraldOrb)" stroke="#0b0f18" stroke-width="3"/>
        <path d="M122 158 L134 158 L138 184 L118 184 Z" fill="url(#emeraldOrb)" stroke="#0b0f18" stroke-width="3" stroke-linejoin="round"/>
      </g>
    </g>
    <!-- Subtle electric spark arc across shackle -->
    <path d="M62 84 L80 74 L76 92 L92 84" fill="none" stroke="#8ff7d4" stroke-width="4" stroke-linecap="round" stroke-linejoin="round" filter="url(#softGlow)"/>
    <path d="M194 84 L176 74 L180 92 L164 84" fill="none" stroke="#8ff7d4" stroke-width="4" stroke-linecap="round" stroke-linejoin="round" filter="url(#softGlow)"/>
  `),

  // 11. 重启极锥 (Sculpted Victorian Brass-and-Sapphire Polarity Obelisk Cone + Orbital Rings)
  explore_restart: wrapSvg('#1d5f85', '0.6', `
    <g filter="url(#softGlow)" opacity="0.85">
      <ellipse cx="128" cy="132" rx="80" ry="26" transform="rotate(-18 128 132)" fill="none" stroke="#78e8ff" stroke-width="5.5"/>
    </g>
    <g filter="url(#objShadow)">
      <!-- Upper faceted arcane sapphire crystal cone -->
      <polygon points="128,36 164,124 128,144 92,124" fill="url(#cyanOrb)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <polygon points="128,36 128,144 92,124" fill="#ffffff" opacity="0.22"/>
      <!-- Lower inverted brass filigree cone -->
      <polygon points="128,220 160,136 128,154 96,136" fill="url(#goldV)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <!-- Central equator brass gyro collar -->
      <ellipse cx="128" cy="134" rx="46" ry="14" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4.5"/>
      <circle cx="128" cy="134" r="9" fill="#ffffff" stroke="#186085" stroke-width="3" filter="url(#softGlow)"/>
    </g>
    <!-- Front portion of glowing orbital arc -->
    <path d="M56 154 C88 168 176 144 202 110" fill="none" stroke="#bdf8ff" stroke-width="5" stroke-linecap="round" filter="url(#softGlow)"/>
  `),

  // 12. 重现街景 (Vintage Victorian Brass Bellows Folding Camera + Glowing Teal Lens)
  explore_scene: wrapSvg('#1d6e6e', '0.56', `
    <g filter="url(#objShadow)">
      <!-- Top brass viewfinder & flash knob -->
      <rect x="102" y="56" width="52" height="22" rx="6" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4.5"/>
      <circle cx="174" cy="70" r="10" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4"/>
      <circle cx="80" cy="72" r="8" fill="url(#copperV)" stroke="#0b0f18" stroke-width="4"/>
      <!-- Main leather & mahogany vintage camera body -->
      <rect x="46" y="76" width="164" height="122" rx="16" fill="url(#woodV)" stroke="#0b0f18" stroke-width="5.5"/>
      <!-- Top & bottom brushed brass trim plates -->
      <path d="M48 96 L48 90 C48 81 55 76 64 76 L192 76 C201 76 208 81 208 90 L208 96 Z" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4"/>
      <path d="M48 180 L208 180 L208 186 C208 193 201 198 192 198 L64 198 C55 198 48 193 48 186 Z" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4"/>
      <!-- Dark leather texture panel -->
      <rect x="58" y="102" width="140" height="72" rx="8" fill="#1a2230" stroke="#614222" stroke-width="3"/>
      <!-- Large brass lens barrel -->
      <circle cx="128" cy="138" r="46" fill="url(#goldV)" stroke="#0b0f18" stroke-width="5"/>
      <circle cx="128" cy="138" r="35" fill="#101a26" stroke="#0b0f18" stroke-width="3.5"/>
      <circle cx="128" cy="138" r="28" fill="url(#cyanOrb)"/>
      <!-- Spectral golden lens flare inside camera glass -->
      <path d="M128 118 L133 133 L148 138 L133 143 L128 158 L123 143 L108 138 L123 133 Z" fill="#fff7d6" opacity="0.92"/>
      <circle cx="114" cy="124" r="6" fill="#ffffff" opacity="0.8"/>
    </g>
  `),

  // 13. 古迹修复 (Crossed Antique Brass Wrench & Hammer over Glowing Fractured Marble Relic)
  explore_repair: wrapSvg('#1f6b50', '0.56', `
    <g filter="url(#objShadow)">
      <!-- Fractured antique marble relic crest behind tools -->
      <polygon points="128,46 184,78 176,174 128,208 80,174 72,78" fill="url(#silverV)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <!-- Glowing emerald-gold kintsugi restoration cracks -->
      <path d="M128 52 L118 106 L142 138 L124 198 M118 106 L82 118 M142 138 L174 126" fill="none" stroke="#85f7c2" stroke-width="5" stroke-linecap="round" stroke-linejoin="round" filter="url(#softGlow)"/>
      <!-- Crossed antique brass precision wrench -->
      <g transform="rotate(-42 128 128)">
        <rect x="118" y="68" width="20" height="128" rx="9" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4.5"/>
        <path d="M104 62 C104 42 152 42 152 62 C152 78 140 86 128 86 C116 86 104 78 104 62 Z M118 46 L118 66 L138 66 L138 46 Z" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4.5" fill-rule="evenodd"/>
      </g>
      <!-- Crossed jeweler's restoration hammer -->
      <g transform="rotate(42 128 128)">
        <rect x="119" y="76" width="18" height="122" rx="8" fill="url(#woodV)" stroke="#0b0f18" stroke-width="4.5"/>
        <rect x="92" y="54" width="72" height="28" rx="8" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4.5"/>
        <rect x="98" y="60" width="18" height="16" rx="3" fill="#fff2cc" opacity="0.55"/>
      </g>
    </g>
  `),

  // 14. 猫咪出逃 (Charming Stylized Victorian Tuxedo Detective Cat + Brass Bell Collar)
  explore_cat: wrapSvg('#1f7865', '0.62', `
    <g filter="url(#objShadow)">
      <!-- Pointed alert cat ears -->
      <path d="M64 114 L52 40 L110 74 Z" fill="#2c384e" stroke="#0b0f18" stroke-width="5.5" stroke-linejoin="round"/>
      <path d="M192 114 L204 40 L146 74 Z" fill="#2c384e" stroke="#0b0f18" stroke-width="5.5" stroke-linejoin="round"/>
      <!-- Soft warm rose inner ears -->
      <path d="M70 100 L64 58 L98 80 Z" fill="#e692a2"/>
      <path d="M186 100 L192 58 L158 80 Z" fill="#e692a2"/>
      <!-- Cat head silhouette with subtle velvet sheen -->
      <path d="M50 128 C50 80 86 62 128 62 C170 62 206 80 206 128 C206 172 172 200 128 200 C84 200 50 172 50 128 Z" fill="#313f59" stroke="#0b0f18" stroke-width="5.5"/>
      <path d="M76 82 C96 70 122 68 148 74" fill="none" stroke="#7689ab" stroke-width="5" stroke-linecap="round" opacity="0.45"/>
      <!-- Cream tuxedo muzzle & cheek fur -->
      <path d="M128 118 C108 118 92 138 72 158 C86 186 108 198 128 198 C148 198 170 186 184 158 C164 138 148 118 128 118 Z" fill="url(#parchmentV)" stroke="#0b0f18" stroke-width="3.5"/>
      <!-- Large luminous emerald-amber eyes -->
      <ellipse cx="94" cy="124" rx="18" ry="16" fill="url(#emeraldOrb)" stroke="#0b0f18" stroke-width="4.5"/>
      <ellipse cx="162" cy="124" rx="18" ry="16" fill="url(#emeraldOrb)" stroke="#0b0f18" stroke-width="4.5"/>
      <ellipse cx="96" cy="124" rx="6" ry="12" fill="#0d1320"/>
      <ellipse cx="160" cy="124" rx="6" ry="12" fill="#0d1320"/>
      <circle cx="88" cy="117" r="5" fill="#ffffff"/>
      <circle cx="154" cy="117" r="5" fill="#ffffff"/>
      <!-- Cute pink nose & smiling mouth -->
      <polygon points="119,144 137,144 128,154" fill="#f07d92" stroke="#0b0f18" stroke-width="2.5" stroke-linejoin="round"/>
      <path d="M112 162 Q120 170 128 161 Q136 170 144 162" fill="none" stroke="#2c221c" stroke-width="3.8" stroke-linecap="round"/>
      <!-- Crisp whiskers -->
      <path d="M44 142 L78 146 M40 158 L76 155 M212 142 L178 146 M216 158 L180 155" stroke="#f0ead8" stroke-width="3.5" stroke-linecap="round" opacity="0.9"/>
      <!-- Crimson collar & gleaming golden brass bell -->
      <path d="M80 188 Q128 210 176 188" fill="none" stroke="url(#crimsonV)" stroke-width="12" stroke-linecap="round"/>
      <circle cx="128" cy="204" r="15" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4"/>
      <circle cx="128" cy="207" r="3.8" fill="#3a2308"/>
      <circle cx="123" cy="199" r="3.8" fill="#fff9d9" opacity="0.88"/>
    </g>
  `),

  // 15. 捕捉失控电胞 (Luminous Floating Cyan Plasma Sprite inside Brass Containment Ring)
  explore_cell: wrapSvg('#146c8a', '0.65', `
    <g filter="url(#objShadow)">
      <!-- Ornate antique brass astrolabe containment rings -->
      <ellipse cx="128" cy="128" rx="76" ry="30" transform="rotate(-28 128 128)" fill="none" stroke="#0b0f18" stroke-width="14"/>
      <ellipse cx="128" cy="128" rx="76" ry="30" transform="rotate(-28 128 128)" fill="none" stroke="url(#goldV)" stroke-width="7"/>
      <ellipse cx="128" cy="128" rx="76" ry="30" transform="rotate(28 128 128)" fill="none" stroke="#0b0f18" stroke-width="14"/>
      <ellipse cx="128" cy="128" rx="76" ry="30" transform="rotate(28 128 128)" fill="none" stroke="url(#goldV)" stroke-width="7"/>
      <!-- Luminous floating plasma orb core -->
      <circle cx="128" cy="128" r="42" fill="url(#cyanOrb)" stroke="#0b0f18" stroke-width="5" filter="url(#softGlow)"/>
      <circle cx="128" cy="128" r="24" fill="#ffffff" opacity="0.72"/>
      <!-- Crackling energy arcs & bolts inside/around core -->
      <path d="M98 112 L116 122 L108 136 L128 144 L144 126 L158 134" fill="none" stroke="#ffffff" stroke-width="4.5" stroke-linecap="round" stroke-linejoin="round" filter="url(#softGlow)"/>
      <circle cx="68" cy="86" r="5" fill="#9cf7ff" filter="url(#softGlow)"/>
      <circle cx="190" cy="168" r="5" fill="#9cf7ff" filter="url(#softGlow)"/>
      <circle cx="186" cy="82" r="4" fill="#ffe8a3"/>
    </g>
  `),

  // 16. 纸页收藏品 (Antique Ivory Manuscript Scroll + Plum Ribbon & Golden Wax Seal)
  gather_paper: wrapSvg('#663a82', '0.56', `
    <g filter="url(#objShadow)">
      <!-- Back parchment sheet -->
      <path d="M70 54 L178 54 L194 74 L194 198 L70 198 Z" fill="url(#parchmentV)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <!-- Folded dog-ear corner -->
      <polygon points="178,54 194,74 174,74" fill="#c79f5e" stroke="#0b0f18" stroke-width="3.5" stroke-linejoin="round"/>
      <!-- Decorative gilded border & illuminated ink lines -->
      <rect x="84" y="68" width="96" height="114" rx="4" fill="none" stroke="#b0843f" stroke-width="2.5" opacity="0.75"/>
      <rect x="96" y="84" width="22" height="22" rx="4" fill="url(#amethystOrb)" stroke="#0b0f18" stroke-width="2.5"/>
      <rect x="126" y="86" width="42" height="7" rx="3.5" fill="#593f22"/>
      <rect x="126" y="100" width="34" height="6" rx="3" fill="#70512d"/>
      <rect x="96" y="120" width="72" height="6.5" rx="3" fill="#593f22" opacity="0.85"/>
      <rect x="96" y="136" width="66" height="6.5" rx="3" fill="#593f22" opacity="0.8"/>
      <rect x="96" y="152" width="46" height="6.5" rx="3" fill="#593f22" opacity="0.75"/>
      <!-- Rolled scroll bottom bar with brass finials -->
      <rect x="58" y="182" width="146" height="24" rx="12" fill="url(#parchmentV)" stroke="#0b0f18" stroke-width="5"/>
      <circle cx="62" cy="194" r="10" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4"/>
      <circle cx="200" cy="194" r="10" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4"/>
      <!-- Plum silk ribbon & wax seal -->
      <path d="M150 158 L168 158 L174 214 L159 204 L144 214 Z" fill="url(#amethystOrb)" stroke="#0b0f18" stroke-width="3.5" stroke-linejoin="round"/>
      <circle cx="159" cy="166" r="15" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4"/>
      <circle cx="159" cy="166" r="7" fill="#9c4fd4"/>
    </g>
  `),

  // 17. 画作 (Baroque Carved Gold Frame with Moonlit Victorian Spire Oil Painting)
  gather_painting: wrapSvg('#73418c', '0.56', `
    <g filter="url(#objShadow)">
      <!-- Ornate baroque carved-gold frame -->
      <rect x="44" y="54" width="168" height="148" rx="14" fill="url(#goldV)" stroke="#0b0f18" stroke-width="5.5"/>
      <!-- Sculpted corner flourishes -->
      <circle cx="52" cy="62" r="11" fill="url(#goldWarm)" stroke="#0b0f18" stroke-width="3.5"/>
      <circle cx="204" cy="62" r="11" fill="url(#goldWarm)" stroke="#0b0f18" stroke-width="3.5"/>
      <circle cx="52" cy="194" r="11" fill="url(#goldWarm)" stroke="#0b0f18" stroke-width="3.5"/>
      <circle cx="204" cy="194" r="11" fill="url(#goldWarm)" stroke="#0b0f18" stroke-width="3.5"/>
      <!-- Recessed canvas artwork -->
      <rect x="64" y="74" width="128" height="108" rx="4" fill="#211c42" stroke="#472d0d" stroke-width="4"/>
      <!-- Twilight sky gradient inside painting -->
      <rect x="66" y="76" width="124" height="62" fill="#4f377a"/>
      <rect x="66" y="114" width="124" height="32" fill="#9e5a85" opacity="0.65"/>
      <!-- Glowing golden full moon -->
      <circle cx="158" cy="100" r="16" fill="#fff0b8" filter="url(#softGlow)"/>
      <!-- Moonlit Victorian clocktower & cathedral silhouettes -->
      <path d="M66 180 L66 138 L86 124 L98 136 L108 94 L118 134 L138 128 L146 144 L170 132 L190 144 L190 180 Z" fill="#14182b"/>
      <!-- Warm lit window specks & river reflection -->
      <rect x="105" y="128" width="6" height="9" rx="1" fill="#ffd978"/>
      <rect x="82" y="144" width="5" height="7" rx="1" fill="#ffd978"/>
      <path d="M142 162 L176 162 M148 171 L168 171" stroke="#ffe599" stroke-width="3.5" stroke-linecap="round" opacity="0.75"/>
    </g>
  `),

  // 18. 磁声素 (Victorian Brass-Horn Gramophone & Grooved Gold-Label Record)
  gather_phonograph: wrapSvg('#6b3b96', '0.62', `
    <g filter="url(#objShadow)">
      <!-- Glossy grooved vinyl record disk behind/base -->
      <ellipse cx="126" cy="172" rx="74" ry="26" fill="#181c2b" stroke="#0b0f18" stroke-width="5"/>
      <ellipse cx="126" cy="172" rx="58" ry="18" fill="none" stroke="#687696" stroke-width="2.2"/>
      <ellipse cx="126" cy="172" rx="42" ry="13" fill="none" stroke="#687696" stroke-width="2"/>
      <ellipse cx="126" cy="172" rx="22" ry="8" fill="url(#amethystOrb)" stroke="#0b0f18" stroke-width="2.5"/>
      <!-- Mahogany gramophone base cabinet -->
      <path d="M68 174 L184 174 L192 208 L60 208 Z" fill="url(#woodV)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <rect x="86" y="185" width="80" height="12" rx="4" fill="url(#goldV)" stroke="#0b0f18" stroke-width="3"/>
      <!-- Brass tonearm support post -->
      <path d="M164 168 L164 116 C164 104 152 98 140 102" fill="none" stroke="#0b0f18" stroke-width="15" stroke-linecap="round"/>
      <path d="M164 168 L164 116 C164 104 152 98 140 102" fill="none" stroke="url(#goldV)" stroke-width="8" stroke-linecap="round"/>
      <!-- Prominent gleaming-brass morning-glory gramophone horn -->
      <path d="M156 116 C126 114 92 102 58 74 C50 52 70 36 102 36 C138 38 176 72 178 112 Z" fill="url(#goldV)" stroke="#0b0f18" stroke-width="5.5" stroke-linejoin="round"/>
      <path d="M108 48 C134 54 158 76 164 102" fill="none" stroke="#fff7d6" stroke-width="4.5" stroke-linecap="round" opacity="0.65"/>
      <!-- Deep horn interior opening -->
      <ellipse cx="80" cy="66" rx="24" ry="34" transform="rotate(-38 80 66)" fill="#6e4216" stroke="#0b0f18" stroke-width="4.5"/>
      <ellipse cx="86" cy="70" rx="13" ry="20" transform="rotate(-38 86 70)" fill="#2e1806"/>
      <!-- Glowing musical notes / resonance shimmer -->
      <g filter="url(#softGlow)">
        <circle cx="192" cy="78" r="6" fill="#ecc7ff"/>
        <path d="M197 78 L197 48 L214 44 L214 70" fill="none" stroke="#f7e6ff" stroke-width="4.5" stroke-linecap="round" stroke-linejoin="round"/>
        <circle cx="209" cy="72" r="6" fill="#ecc7ff"/>
      </g>
    </g>
  `),

  // 19. 张贴物·公告 (Vintage Pinned Victorian Public Notice Flyer + Brass Tack + Wax Seal)
  gather_notice: wrapSvg('#6e4880', '0.52', `
    <g filter="url(#objShadow)">
      <!-- Slightly tilted weathered notice parchment -->
      <g transform="rotate(-3 128 132)">
        <path d="M62 56 L194 56 L190 202 L166 196 L152 206 L112 198 L94 206 L66 198 Z" fill="url(#parchmentV)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
        <!-- Decorative header banner bar -->
        <rect x="78" y="76" width="100" height="22" rx="4" fill="#63364f" stroke="#0b0f18" stroke-width="3"/>
        <rect x="92" y="84" width="72" height="6" rx="3" fill="#ffeec2"/>
        <!-- Notice emblem portrait box & lines -->
        <rect x="80" y="110" width="42" height="44" rx="4" fill="#d9b77c" stroke="#5e4120" stroke-width="3"/>
        <circle cx="101" cy="126" r="8" fill="#5e4120"/>
        <path d="M88 148 C90 138 112 138 114 148" fill="#5e4120"/>
        <rect x="132" y="114" width="44" height="7" rx="3.5" fill="#5e4120"/>
        <rect x="132" y="129" width="40" height="6.5" rx="3" fill="#5e4120" opacity="0.8"/>
        <rect x="132" y="143" width="32" height="6.5" rx="3" fill="#5e4120" opacity="0.72"/>
        <rect x="80" y="166" width="64" height="6.5" rx="3" fill="#5e4120" opacity="0.75"/>
        <!-- Burgundy wax seal at bottom-right -->
        <circle cx="164" cy="172" r="14" fill="url(#crimsonV)" stroke="#0b0f18" stroke-width="3.5"/>
        <circle cx="164" cy="172" r="7" fill="none" stroke="#ffa8b0" stroke-width="2" opacity="0.7"/>
      </g>
      <!-- Gleaming golden brass thumbtack at top center -->
      <circle cx="128" cy="54" r="14" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4.5"/>
      <circle cx="124" cy="50" r="4" fill="#fff8de" opacity="0.85"/>
    </g>
  `),

  // 20. 市民差事 · 人物对话 (Warm Gilded Victorian Scalloped Speech Medallion + Top-Hat Flourish)
  errand_talk: wrapSvg('#8a6526', '0.58', `
    <g filter="url(#objShadow)">
      <!-- Ornate golden-framed Victorian dialogue bubble -->
      <path d="M52 114 C52 72 86 52 128 52 C170 52 204 72 204 114 C204 152 174 176 136 178 L104 206 L106 176 C72 170 52 146 52 114 Z" fill="url(#goldV)" stroke="#0b0f18" stroke-width="5.5" stroke-linejoin="round"/>
      <!-- Warm dark ivory/espresso inner enamel panel -->
      <path d="M66 114 C66 82 93 66 128 66 C163 66 190 82 190 114 C190 144 166 164 132 165 L114 165 L112 184 L112 164 C84 160 66 140 66 114 Z" fill="#211a14" stroke="#5e3e12" stroke-width="3"/>
      <!-- Three luminous champagne-gold jewel dialogue ellipses -->
      <circle cx="98" cy="115" r="11" fill="url(#amberOrb)" stroke="#0b0f18" stroke-width="3"/>
      <circle cx="128" cy="115" r="12" fill="url(#amberOrb)" stroke="#0b0f18" stroke-width="3"/>
      <circle cx="158" cy="115" r="11" fill="url(#amberOrb)" stroke="#0b0f18" stroke-width="3"/>
      <!-- Subtle specular highlights -->
      <circle cx="95" cy="111" r="3" fill="#ffffff" opacity="0.85"/>
      <circle cx="125" cy="111" r="3.5" fill="#ffffff" opacity="0.85"/>
      <circle cx="155" cy="111" r="3" fill="#ffffff" opacity="0.85"/>
      <!-- Miniature decorative Victorian gold finial atop bubble -->
      <path d="M128 38 L136 52 L128 58 L120 52 Z" fill="url(#goldV)" stroke="#0b0f18" stroke-width="3.5"/>
    </g>
  `),

  // 21. 市民差事 · 到达地点 (Antique Champagne-Gold Victorian Waypoint Pin + Compass Ring)
  errand_arrival: wrapSvg('#8a6526', '0.58', `
    <g filter="url(#objShadow)">
      <!-- Glowing golden compass destination ring on ground -->
      <ellipse cx="128" cy="194" rx="58" ry="18" fill="none" stroke="url(#goldV)" stroke-width="6"/>
      <ellipse cx="128" cy="194" rx="34" ry="10" fill="#ffd978" opacity="0.28"/>
      <!-- Sculpted golden-brass teardrop waypoint marker -->
      <path d="M128 42 C86 42 64 74 64 106 C64 146 112 178 128 196 C144 178 192 146 192 106 C192 74 170 42 128 42 Z" fill="url(#goldV)" stroke="#0b0f18" stroke-width="5.5" stroke-linejoin="round"/>
      <!-- Recessed obsidian bezel inside pin -->
      <circle cx="128" cy="104" r="34" fill="#1e1710" stroke="#5c3d14" stroke-width="4"/>
      <!-- Luminous amber-gold faceted star jewel -->
      <path d="M128 76 L136 96 L156 104 L136 112 L128 132 L120 112 L100 104 L120 96 Z" fill="url(#amberOrb)" stroke="#0b0f18" stroke-width="2.5" filter="url(#softGlow)"/>
    </g>
  `),

  // 22. 市民差事 · 后续任务 (Antique Golden Pocket Watch + Bold Luminous Continuation Arrow)
  errand_follow: wrapSvg('#8a6526', '0.62', `
    <g filter="url(#objShadow)">
      <!-- Pocket watch crown & bow centered comfortably inside safe zone -->
      <rect x="116" y="52" width="24" height="16" rx="4" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4"/>
      <circle cx="128" cy="46" r="10" fill="none" stroke="url(#goldV)" stroke-width="5.5"/>
      <!-- Golden pocket watch casing -->
      <circle cx="128" cy="142" r="64" fill="url(#goldV)" stroke="#0b0f18" stroke-width="5.5"/>
      <circle cx="128" cy="142" r="50" fill="#1e1811" stroke="#5e3d12" stroke-width="3.5"/>
      <!-- Watch dial ticks -->
      <circle cx="128" cy="100" r="3.5" fill="#ffe6a8"/>
      <circle cx="170" cy="142" r="3.5" fill="#ffe6a8"/>
      <circle cx="128" cy="184" r="3.5" fill="#ffe6a8"/>
      <circle cx="86" cy="142" r="3.5" fill="#ffe6a8"/>
      <!-- Bold sweeping luminous amber continuation arrow across dial -->
      <g filter="url(#softGlow)">
        <path d="M92 154 C96 114 134 106 156 128" fill="none" stroke="#ffe48f" stroke-width="13" stroke-linecap="round"/>
        <polygon points="172,142 134,144 156,112" fill="#fff7d4" stroke="#0b0f18" stroke-width="3.5" stroke-linejoin="round"/>
      </g>
      <circle cx="128" cy="142" r="8" fill="url(#goldV)" stroke="#0b0f18" stroke-width="3"/>
    </g>
  `),

  // 23. 轶闻任务 · 人物对话 (Sterling-Silver & Moonlit-Blue Speech Cameo + Crescent Moon)
  anecdote_talk: wrapSvg('#355887', '0.58', `
    <g filter="url(#objShadow)">
      <!-- Sterling silver Victorian cameo speech bubble -->
      <path d="M52 114 C52 72 86 52 128 52 C170 52 204 72 204 114 C204 152 174 176 136 178 L104 206 L106 176 C72 170 52 146 52 114 Z" fill="url(#silverV)" stroke="#0b0f18" stroke-width="5.5" stroke-linejoin="round"/>
      <!-- Deep moonlit sapphire inner enamel -->
      <path d="M66 114 C66 82 93 66 128 66 C163 66 190 82 190 114 C190 144 166 164 132 165 L114 165 L112 184 L112 164 C84 160 66 140 66 114 Z" fill="#131e33" stroke="#4c6487" stroke-width="3"/>
      <!-- Luminous silver crescent moon + star inside speech cameo -->
      <path d="M132 84 C112 86 98 102 100 122 C102 140 118 152 138 148 C122 144 116 130 118 114 C120 100 126 90 132 84 Z" fill="#e8f4ff" stroke="#0b0f18" stroke-width="3" filter="url(#softGlow)"/>
      <path d="M150 96 L155 110 L169 115 L155 120 L150 134 L145 120 L131 115 L145 110 Z" fill="#a8dcff" filter="url(#softGlow)"/>
    </g>
  `),

  // 24. 轶闻任务 · 到达地点 (Sterling-Silver Victorian Astrolabe Destination Pin + Sapphire Star)
  anecdote_arrival: wrapSvg('#355887', '0.58', `
    <g filter="url(#objShadow)">
      <!-- Moonlit silver destination ripple ring -->
      <ellipse cx="128" cy="194" rx="58" ry="18" fill="none" stroke="url(#silverV)" stroke-width="6"/>
      <ellipse cx="128" cy="194" rx="34" ry="10" fill="#9cd0ff" opacity="0.28"/>
      <!-- Sculpted sterling-silver teardrop astrolabe pin -->
      <path d="M128 42 C86 42 64 74 64 106 C64 146 112 178 128 196 C144 178 192 146 192 106 C192 74 170 42 128 42 Z" fill="url(#silverV)" stroke="#0b0f18" stroke-width="5.5" stroke-linejoin="round"/>
      <circle cx="128" cy="104" r="34" fill="#121c30" stroke="#536b8c" stroke-width="4"/>
      <!-- Pale sapphire 4-point compass star -->
      <path d="M128 74 L136 96 L158 104 L136 112 L128 134 L120 112 L98 104 L120 96 Z" fill="url(#cyanOrb)" stroke="#0b0f18" stroke-width="2.5" filter="url(#softGlow)"/>
    </g>
  `),

  // 25. 轶闻任务 · 地面引导 (Bold Curving Luminous Moonlit Detective Footprints & Guiding Star)
  anecdote_guide: wrapSvg('#2c5d8c', '0.68', `
    <g filter="url(#softGlow)" opacity="0.88">
      <!-- Bold curving glowing trail ribbon -->
      <path d="M52 198 C84 166 156 142 184 74" fill="none" stroke="#7dd4ff" stroke-width="14" stroke-linecap="round"/>
      <path d="M52 198 C84 166 156 142 184 74" fill="none" stroke="#eaf8ff" stroke-width="5" stroke-linecap="round"/>
    </g>
    <g filter="url(#objShadow)">
      <!-- Bold stylized luminous Victorian boot prints stepping along path -->
      <g transform="translate(80,166) rotate(32)">
        <ellipse cx="0" cy="-12" rx="17" ry="23" fill="url(#silverV)" stroke="#0b0f18" stroke-width="4.5"/>
        <rect x="-13" y="14" width="26" height="15" rx="6" fill="url(#silverV)" stroke="#0b0f18" stroke-width="4.5"/>
      </g>
      <g transform="translate(136,132) rotate(24)">
        <ellipse cx="0" cy="-12" rx="17" ry="23" fill="url(#cyanOrb)" stroke="#0b0f18" stroke-width="4.5"/>
        <rect x="-13" y="14" width="26" height="15" rx="6" fill="url(#cyanOrb)" stroke="#0b0f18" stroke-width="4.5"/>
      </g>
      <!-- Large guiding compass star at top-right -->
      <path d="M180 42 L191 72 L220 82 L191 92 L180 122 L169 92 L140 82 L169 72 Z" fill="#ffffff" stroke="#184a7a" stroke-width="3.5" filter="url(#softGlow)"/>
    </g>
    <circle cx="104" cy="96" r="4.5" fill="#bfe6ff" opacity="0.9"/>
    <circle cx="174" cy="172" r="4" fill="#bfe6ff" opacity="0.78"/>
  `),

  // 26. 可回收白砂 (Victorian Apothecary Crystal Vial of Shimmering Pearlescent Alchemy Sand)
  gather_whitesand: wrapSvg('#367350', '0.58', `
    <g filter="url(#objShadow)">
      <!-- Cork stopper & antique brass collar -->
      <path d="M104 38 L152 38 L147 68 L109 68 Z" fill="url(#woodV)" stroke="#0b0f18" stroke-width="4.5" stroke-linejoin="round"/>
      <rect x="98" y="62" width="60" height="16" rx="6" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4.5"/>
      <!-- Round-bellied faceted apothecary glass flask -->
      <path d="M106 78 L106 96 C72 108 56 136 58 166 C60 198 90 218 128 218 C166 218 196 198 198 166 C200 136 184 108 150 96 L150 78 Z" fill="#1b333a" stroke="#0b0f18" stroke-width="5.5" stroke-linejoin="round"/>
      <!-- Brass filigree belt band wrapping middle of flask -->
      <path d="M62 150 Q128 166 194 150" fill="none" stroke="url(#goldV)" stroke-width="7"/>
      <!-- Shimmering pearlescent white-champagne alchemy sand inside -->
      <path d="M66 146 C92 134 118 152 146 140 C164 134 178 140 190 148 C192 188 164 210 128 210 C92 210 64 188 66 146 Z" fill="url(#parchmentV)" stroke="#0b0f18" stroke-width="3.5"/>
      <path d="M74 156 C100 144 128 158 182 150 C180 184 156 202 128 202 C100 202 76 184 74 156 Z" fill="url(#silverV)" opacity="0.72"/>
      <path d="M84 162 C108 154 134 166 170 158" fill="none" stroke="#ffffff" stroke-width="4.5" stroke-linecap="round" opacity="0.9"/>
      <!-- Curved crystal glass specular shine -->
      <path d="M78 124 C74 142 76 164 86 180" fill="none" stroke="#ffffff" stroke-width="6.5" stroke-linecap="round" opacity="0.62"/>
      <!-- Sparkling alchemy motes rising inside glass -->
      <circle cx="116" cy="122" r="4.5" fill="#ffffff" filter="url(#softGlow)"/>
      <circle cx="142" cy="114" r="3.5" fill="#dfffe8"/>
      <circle cx="132" cy="134" r="3" fill="#fff5cc"/>
    </g>
  `),

  // 27. 小罐螺 (Whimsical Luminous Victorian Iridescent Brass-Banded Jar Snail)
  gather_snail: wrapSvg('#2b6b4c', '0.56', `
    <g filter="url(#objShadow)">
      <!-- Soft luminous pale-sage snail body & raised head -->
      <path d="M54 184 C54 170 76 164 114 164 L168 164 C180 156 184 134 196 126 C206 122 214 130 212 144 C208 166 196 194 164 198 L72 198 C58 198 54 192 54 184 Z" fill="url(#emeraldOrb)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <!-- Glowing snail antennae -->
      <path d="M196 126 C198 106 208 98 214 96" fill="none" stroke="#9cf5be" stroke-width="4.5" stroke-linecap="round"/>
      <path d="M188 130 C182 110 186 98 192 92" fill="none" stroke="#9cf5be" stroke-width="4.5" stroke-linecap="round"/>
      <circle cx="214" cy="96" r="5" fill="#fff7c4" stroke="#0b0f18" stroke-width="2.5"/>
      <circle cx="192" cy="92" r="5" fill="#fff7c4" stroke="#0b0f18" stroke-width="2.5"/>
      <!-- Iridescent turquoise-emerald spiral glass-jar shell -->
      <circle cx="116" cy="126" r="56" fill="url(#cyanOrb)" stroke="#0b0f18" stroke-width="5.5"/>
      <!-- Brass spiral bands & mechanical jar trim on shell -->
      <path d="M116 74 C148 74 168 98 168 126 C168 156 144 176 116 176 C90 176 74 156 74 132 C74 110 92 94 114 94 C132 94 144 108 144 124 C144 138 132 146 120 146 C110 146 104 138 106 128" fill="none" stroke="url(#goldV)" stroke-width="8" stroke-linecap="round"/>
      <circle cx="114" cy="126" r="10" fill="url(#goldV)" stroke="#0b0f18" stroke-width="3.5"/>
      <!-- Shell glass highlight -->
      <path d="M84 96 C92 84 106 80 120 80" fill="none" stroke="#ffffff" stroke-width="5" stroke-linecap="round" opacity="0.65"/>
    </g>
  `),

  // 28. 短效电激核心 (Steampunk Copper-Capped Glass Capacitor Core with Emerald-Cyan Electric Coil)
  gather_electrocore: wrapSvg('#1d6e5a', '0.62', `
    <g filter="url(#objShadow)">
      <!-- Angled steampunk crystal capacitor battery -->
      <g transform="rotate(-18 128 128)">
        <!-- Top & bottom copper-brass terminal caps -->
        <rect x="112" y="34" width="32" height="16" rx="5" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4.5"/>
        <rect x="82" y="48" width="92" height="24" rx="8" fill="url(#copperV)" stroke="#0b0f18" stroke-width="5"/>
        <rect x="82" y="184" width="92" height="24" rx="8" fill="url(#copperV)" stroke="#0b0f18" stroke-width="5"/>
        <rect x="112" y="206" width="32" height="14" rx="5" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4.5"/>
        <!-- Faceted glowing glass core cylinder -->
        <rect x="90" y="72" width="76" height="112" rx="10" fill="#102930" stroke="#0b0f18" stroke-width="5"/>
        <rect x="98" y="78" width="60" height="100" rx="6" fill="url(#emeraldOrb)" opacity="0.88"/>
        <!-- Inner glowing electric coil filament -->
        <path d="M128 84 L112 104 L144 120 L110 138 L142 154 L126 174" fill="none" stroke="#ffffff" stroke-width="6" stroke-linecap="round" stroke-linejoin="round" filter="url(#softGlow)"/>
        <!-- Side brass structural struts -->
        <rect x="80" y="72" width="12" height="112" rx="4" fill="url(#goldV)" stroke="#0b0f18" stroke-width="3.5"/>
        <rect x="164" y="72" width="12" height="112" rx="4" fill="url(#goldV)" stroke="#0b0f18" stroke-width="3.5"/>
      </g>
    </g>
    <circle cx="64" cy="96" r="4" fill="#94ffd8" filter="url(#softGlow)"/>
    <circle cx="196" cy="156" r="4" fill="#94ffd8" filter="url(#softGlow)"/>
  `),

  // 29. 金枝槲寄生 (Golden-Stemmed Emerald Mistletoe Branch with Luminous Pearlescent Berries)
  gather_mistletoe: wrapSvg('#2b693c', '0.56', `
    <g filter="url(#objShadow)">
      <!-- Gilded curving botanical stems -->
      <path d="M128 208 C128 164 126 124 128 62" fill="none" stroke="#0b0f18" stroke-width="14" stroke-linecap="round"/>
      <path d="M128 208 C128 164 126 124 128 62" fill="none" stroke="url(#goldV)" stroke-width="7.5" stroke-linecap="round"/>
      <path d="M128 154 C100 136 74 114 60 88" fill="none" stroke="url(#goldV)" stroke-width="6.5" stroke-linecap="round"/>
      <path d="M128 154 C156 136 182 114 196 88" fill="none" stroke="url(#goldV)" stroke-width="6.5" stroke-linecap="round"/>
      <!-- Lush hand-painted emerald & gilded-vein leaves -->
      <path d="M126 132 C84 124 52 94 52 66 C80 62 114 88 126 132 Z" fill="url(#emeraldOrb)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <path d="M130 132 C172 124 204 94 204 66 C176 62 142 88 130 132 Z" fill="url(#emeraldOrb)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <path d="M126 172 C84 176 54 156 48 130 C76 124 108 142 126 172 Z" fill="url(#emeraldOrb)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <path d="M130 172 C172 176 202 156 208 130 C180 124 148 142 130 172 Z" fill="url(#emeraldOrb)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <!-- Top crown leaves -->
      <path d="M128 96 C104 72 104 46 128 36 C152 46 152 72 128 96 Z" fill="url(#emeraldOrb)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <!-- Golden leaf midrib veins -->
      <path d="M68 78 L118 122 M188 78 L138 122 M64 142 L116 164 M192 142 L140 164 M128 48 L128 90" stroke="#ffe599" stroke-width="2.5" stroke-linecap="round" opacity="0.8"/>
      <!-- Luminous clustered pearl-gold mistletoe berries -->
      <g filter="url(#softGlow)">
        <circle cx="114" cy="136" r="14" fill="url(#parchmentV)" stroke="#0b0f18" stroke-width="4"/>
        <circle cx="142" cy="136" r="14" fill="url(#parchmentV)" stroke="#0b0f18" stroke-width="4"/>
        <circle cx="128" cy="154" r="15" fill="url(#amberOrb)" stroke="#0b0f18" stroke-width="4"/>
        <circle cx="128" cy="116" r="12" fill="url(#parchmentV)" stroke="#0b0f18" stroke-width="3.5"/>
      </g>
      <circle cx="109" cy="131" r="4" fill="#ffffff" opacity="0.9"/>
      <circle cx="137" cy="131" r="4" fill="#ffffff" opacity="0.9"/>
      <circle cx="123" cy="149" r="4.5" fill="#ffffff" opacity="0.92"/>
    </g>
  `),

  // 30. 特殊收藏品 (Victorian Royal Amethyst-Ribbon Ceremonial Medal + Faceted Star Crest)
  collect_special: wrapSvg('#7d3e99', '0.64', `
    <g filter="url(#objShadow)">
      <!-- Royal crimson-amethyst ceremonial collar ribbons -->
      <path d="M64 40 L108 40 L132 104 L96 108 Z" fill="url(#amethystOrb)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <path d="M192 40 L148 40 L124 104 L160 108 Z" fill="url(#amethystOrb)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <path d="M78 44 L98 44 L116 98" fill="none" stroke="#f7d8ff" stroke-width="3.5" opacity="0.55"/>
      <path d="M178 44 L158 44 L140 98" fill="none" stroke="#f7d8ff" stroke-width="3.5" opacity="0.55"/>
      <!-- Ornate brass suspension bar & ring -->
      <rect x="98" y="94" width="60" height="16" rx="6" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4.5"/>
      <!-- Heavy carved Victorian gold medallion body -->
      <circle cx="128" cy="154" r="56" fill="url(#goldV)" stroke="#0b0f18" stroke-width="5.5"/>
      <circle cx="128" cy="154" r="44" fill="#231236" stroke="#6b4514" stroke-width="3.5"/>
      <circle cx="128" cy="154" r="37" fill="none" stroke="#e8be6b" stroke-width="2" stroke-dasharray="5 4" opacity="0.8"/>
      <!-- Luminous 4-point faceted royal star emblem -->
      <g filter="url(#softGlow)">
        <path d="M128 118 L138 144 L164 154 L138 164 L128 190 L118 164 L92 154 L118 144 Z" fill="url(#amberOrb)" stroke="#0b0f18" stroke-width="3" stroke-linejoin="round"/>
        <path d="M128 130 L133 149 L152 154 L133 159 L128 178 L123 159 L104 154 L123 149 Z" fill="#fff9e2" opacity="0.92"/>
      </g>
    </g>
    <circle cx="64" cy="130" r="3" fill="#f2c4ff" opacity="0.85"/>
    <circle cx="192" cy="130" r="3" fill="#ffe6a8" opacity="0.85"/>
  `),

  // 31. 典籍馆藏 (Gilded Victorian Hardcover Archival Codex with Brass Clasps & Ribbon Bookmark)
  catalog_book: wrapSvg('#6b3b8c', '0.58', `
    <g filter="url(#objShadow)">
      <!-- Crimson-plum ribbon bookmark dangling beneath pages -->
      <path d="M148 188 L166 188 L166 226 L157 216 L148 226 Z" fill="url(#crimsonV)" stroke="#0b0f18" stroke-width="4" stroke-linejoin="round"/>
      <!-- Thick gilded page block edge -->
      <path d="M72 52 L182 52 C192 52 198 58 198 68 L198 190 C198 200 192 206 182 206 L72 206 C60 206 54 198 54 188 L54 70 C54 60 60 52 72 52 Z" fill="url(#parchmentV)" stroke="#0b0f18" stroke-width="5.5" stroke-linejoin="round"/>
      <!-- Main leather-bound royal plum codex cover -->
      <path d="M68 48 L178 48 C186 48 192 54 192 62 L192 182 C192 190 186 196 178 196 L68 196 C58 196 54 188 54 180 L54 64 C54 56 58 48 68 48 Z" fill="url(#amethystOrb)" stroke="#0b0f18" stroke-width="5.5" stroke-linejoin="round"/>
      <!-- Ribbed book spine -->
      <rect x="56" y="50" width="24" height="144" rx="5" fill="#2c144a" stroke="#0b0f18" stroke-width="4"/>
      <line x1="58" y1="78" x2="78" y2="78" stroke="url(#goldV)" stroke-width="5"/>
      <line x1="58" y1="122" x2="78" y2="122" stroke="url(#goldV)" stroke-width="5"/>
      <line x1="58" y1="166" x2="78" y2="166" stroke="url(#goldV)" stroke-width="5"/>
      <!-- Gilded inlaid frame & library crest on cover -->
      <rect x="92" y="64" width="84" height="116" rx="6" fill="none" stroke="url(#goldV)" stroke-width="4"/>
      <path d="M134 86 L154 122 L134 158 L114 122 Z" fill="url(#goldV)" stroke="#0b0f18" stroke-width="3.5" stroke-linejoin="round"/>
      <circle cx="134" cy="122" r="10" fill="#fff6d6" stroke="#4d267a" stroke-width="2.5"/>
      <!-- Brass latch clasp on fore-edge -->
      <rect x="178" y="110" width="24" height="24" rx="5" fill="url(#goldV)" stroke="#0b0f18" stroke-width="4"/>
      <circle cx="190" cy="122" r="3.5" fill="#3a2308"/>
    </g>
  `),

  // 32. 街谈巷议 (Moonlit Violet-Gold Victorian Parlor Speech Cameo + Twin Story Quotes)
  catalog_story: wrapSvg('#5a3d8a', '0.58', `
    <g filter="url(#objShadow)">
      <!-- Background secondary dialogue cameo -->
      <path d="M98 62 C98 46 118 38 148 38 C184 38 208 56 208 86 C208 112 192 128 166 132 L174 152 L148 134 C118 132 98 112 98 86 Z" fill="url(#goldV)" stroke="#0b0f18" stroke-width="5" stroke-linejoin="round"/>
      <path d="M110 86 C110 64 126 50 148 50 C176 50 196 64 196 86 C196 106 180 120 156 122 L152 122 C126 122 110 106 110 86 Z" fill="#23163b" stroke="#6b4514" stroke-width="3"/>
      <!-- Foreground ornate plum-enamel speech bubble -->
      <path d="M46 126 C46 90 78 72 118 72 C158 72 188 90 188 126 C188 160 160 180 124 182 L90 208 L94 180 C64 174 46 154 46 126 Z" fill="url(#amethystOrb)" stroke="#0b0f18" stroke-width="5.5" stroke-linejoin="round"/>
      <!-- Gilded filigree inner border -->
      <path d="M58 126 C58 98 84 84 118 84 C152 84 176 98 176 126 C176 152 154 168 122 170 L102 170 L98 186 L98 168 C74 164 58 148 58 126 Z" fill="#1b1230" stroke="url(#goldV)" stroke-width="3.5"/>
      <!-- Stylized golden book-story quote glyphs & sparkle -->
      <g filter="url(#softGlow)">
        <circle cx="94" cy="122" r="9" fill="url(#amberOrb)"/>
        <path d="M101 124 C101 136 94 142 86 144" fill="none" stroke="#ffe599" stroke-width="5" stroke-linecap="round"/>
        <circle cx="124" cy="122" r="9" fill="url(#amberOrb)"/>
        <path d="M131 124 C131 136 124 142 116 144" fill="none" stroke="#ffe599" stroke-width="5" stroke-linecap="round"/>
        <path d="M150 112 L154 123 L165 127 L154 131 L150 142 L146 131 L135 127 L146 123 Z" fill="#fff6d6"/>
      </g>
    </g>
  `),
};
