import type { ReactNode } from "react";

const logo = new URL("../../src-tauri/icons/128x128.png", import.meta.url).href;

function Pair({ children }: { children: ReactNode }) {
  return <>{children}<g transform="translate(64 0) scale(-1 1)">{children}</g></>;
}

function Face({ tongue = false, eyes = 11, y = 32, nose = 36, smile = false, blush = true }) {
  return <>
    <Pair>
      {smile
        ? <path d={`M${29 - eyes} ${y}q3 -4 6 0`} fill="none" stroke="#34252a" strokeWidth="2.3" strokeLinecap="round" />
        : <g transform={`translate(${32 - eyes} ${y})`}>
          <ellipse fill="#28232a" rx="2.85" ry="3.55"/>
          <circle fill="white" cx=".8" cy="-1.3" r="1"/>
        </g>}
      {blush && <ellipse fill="#f18f79" opacity=".6" cx={28 - eyes} cy={y + 6} rx="3.4" ry="1.9"/>}
    </Pair>
    <g transform={`translate(0 ${nose - 36})`}>
      {tongue && <path fill="#ed807c" d="M28 43Q32 40 36 43V46A4 4 0 0 1 28 46Z"/>}
      <path d="M32 38V41M25 41Q28 46 32 41Q36 46 39 41" fill="none" stroke="#422e2b" strokeLinecap="round" strokeWidth="1.7"/>
      <path fill="#28232a" d="M27.5 36Q28 33 32 34Q36 33 36.5 36Q36 39 32 40Q28 39 27.5 36"/>
    </g>
  </>;
}

// Array position + 1 is a persisted profile ID. Append new breeds and update
// LAST_BOT_AVATAR in the core. The application mark has always been ID 0.
const dogs = [
  {
    breed: "corgi", sky: "#ffdeb0", fur: "#e59947", collar: "#954927", tilt: -5,
    head: <>
      <Pair>
        <path d="M10 34Q4 19 9 6Q12 2 27 18Z"/>
        <path fill="#ab5329" d="M13 26Q9 19 12 11L22 20Z"/>
        <path fill="#f6a98c" d="M14 24L14 15L20 21Z"/>
      </Pair>
      <path d="M10 29Q12 13 32 13Q52 13 54 29L56 39Q56 54 32 54T8 39Z"/>
      <path fill="#fff4da" d="M9 38Q26 40 29 21Q32 12 35 21Q38 40 55 38Q54 54 32 54T9 38"/>
      <Face tongue/>
    </>,
  },
  {
    breed: "borderCollie", sky: "#bfdeef", fur: "#303542", collar: "#29738a", tilt: 4,
    head: <>
      <path d="M11 27Q6 15 10 6Q14 4 25 15M39 15Q50 2 55 8L62 20Q60 24 51 20L51 28"/>
      <path fill="#9d716c" d="M13 23L12 10L22 19Z"/>
      <path d="M11 26Q15 13 28 13L26 9L34 12L39 9L38 14Q53 16 54 32L59 41L54 40L56 46Q49 54 32 54T8 46L10 40L5 41Z"/>
      <path fill="#fffaf1" d="M9 42Q26 41 27 26L31 13L35 19L34 26Q38 40 55 40L49 48L51 49L39 54L32 57L24 53L15 51L17 48Z"/>
      <Pair>
        <ellipse fill="#746e72" cx="21" cy="31" rx="4.2" ry="4.6"/>
        <ellipse fill="#fff8ec" cx="21" cy="23.5" rx="3" ry="1.5"/>
      </Pair>
      <Face y={31} blush={false}/>
    </>,
  },
  {
    breed: "golden", sky: "#cfebca", fur: "#f3cb7e", collar: "#ae6b36", tilt: -4,
    head: <>
      <Pair>
        <path fill="#bd752f" d="M24 14Q8 11 3 31Q-1 51 14 48L19 43Z"/>
        <path fill="#dc963e" d="M19 16Q5 19 5 40L9 36L8 43L15 40Z"/>
      </Pair>
      <path d="M10 33Q10 11 32 11T54 33L56 43L52 42L53 47Q44 55 32 55T11 47L12 42L8 43Z"/>
      <path fill="#fff0cd" d="M11 41Q20 43 24 35Q32 29 40 35Q44 43 53 41Q52 54 32 54T11 41"/>
      <Pair><ellipse fill="#ffe2a5" cx="21" cy="24" rx="4" ry="2"/></Pair>
      <Face tongue/>
    </>,
  },
  {
    breed: "husky", sky: "#ddd7fc", fur: "#7c8aa9", collar: "#44516e", tilt: 3,
    head: <>
      <Pair>
        <path d="M9 34Q6 18 12 5Q15 2 27 18Z"/>
        <path fill="#404e6b" d="M12 26L14 11L23 20Z"/>
        <path fill="#f1b0a8" d="M14 26L15 16L21 21Z"/>
      </Pair>
      <path d="M9 29Q12 13 32 13Q52 13 55 29L57 39Q54 54 32 54T7 39Z"/>
      <path fill="#fffbf4" d="M8 39Q15 15 26 26L32 33L38 26Q49 15 56 39Q52 54 32 54T8 39"/>
      <Pair><circle fill="#79c7e4" cx="21" cy="32" r="4.2"/></Pair>
      <Face/>
    </>,
  },
  {
    breed: "beagle", sky: "#ffd3ca", fur: "#b26947", collar: "#613827", tilt: -5,
    head: <>
      <Pair><path fill="#62382b" d="M25 15Q5 12 2 33Q0 52 12 50L22 41Z"/></Pair>
      <path d="M10 29Q12 13 32 13Q52 13 54 29L55 39Q55 54 32 54T9 39Z"/>
      <path fill="#fff3dc" d="M9 38Q26 40 29 21Q32 12 35 21Q38 40 55 38Q54 54 32 54T9 38"/>
      <Face tongue/>
    </>,
  },
  {
    breed: "germanShepherd", sky: "#f9d690", fur: "#ce873d", collar: "#364552", tilt: 2,
    head: <>
      <Pair>
        <path fill="#352e32" d="M12 34Q6 17 10 4Q14 2 26 18Z"/>
        <path fill="#cb8058" d="M14 26L12 10L23 21Z"/>
      </Pair>
      <path d="M12 25Q16 13 32 13T52 25L56 40L51 39L53 45L39 53H25L11 45L13 39L8 40Z"/>
      <path fill="#463836" d="M13 24Q19 12 32 12T51 24Q40 20 36 35H28Q24 20 13 24"/>
      <Pair><path fill="#f2be74" d="M13 30Q19 22 25 29L22 35L16 35Z"/></Pair>
      <path fill="#554344" d="M18 44Q24 31 32 32T46 44Q44 55 32 55T18 44"/>
      <ellipse fill="#b28a70" cx="32" cy="44" rx="10" ry="6"/>
      <Face eyes={10} y={31} nose={38} tongue blush={false}/>
    </>,
  },
  {
    breed: "oldEnglish", sky: "#b9e3dc", fur: "#8795a5", collar: "#44737c", tilt: -3,
    head: <>
      <path d="M5 26Q7 9 32 10T59 26Q65 41 56 48L55 43Q51 55 32 54T9 43L8 48Q0 44 5 26"/>
      <path fill="#fffdf5" d="M11 33Q5 15 19 14Q21 5 31 8Q42 3 47 14Q60 16 53 33L55 43L51 41L50 49L45 48L43 53L37 52L32 56L27 52L21 54L19 48L14 50L13 42L8 44Z"/>
      <Pair><ellipse fill="#c7d0d7" cx="21" cy="31" rx="7" ry="6"/></Pair>
      <Face y={32} nose={38} tongue/>
      <path fill="#e2e8eb" d="M12 25L17 35L23 30L24 35L32 29L37 34L41 28L47 33L52 25Z"/>
      <path fill="#fffdf5" d="M11 23Q20 13 32 14T53 23L49 31L44 24L38 32L36 25L27 33L28 25L17 33L18 26L12 30Z"/>
    </>,
  },
  {
    breed: "aussie", sky: "#f8d4e4", fur: "#a2aebb", collar: "#7a537a", tilt: 5,
    head: <>
      <path d="M10 25Q12 11 32 11T54 25L59 41L55 40L56 47L50 46Q47 54 32 54T14 46L8 47L9 40L5 41Z"/>
      <Pair>
        <path fill="#444252" d="M23 14Q14 7 8 14L2 28Q3 33 11 30Z"/>
        <path fill="#e4a05e" d="M11 36Q19 32 26 38L21 49L13 43L9 44Z"/>
      </Pair>
      <path fill="#484758" d="M14 30Q9 24 18 19L26 15L27 22L24 29Z M36 12Q46 13 48 18L42 25L36 21Z M48 31L52 26L55 36L49 35Z"/>
      <path fill="#fff6e6" d="M14 44Q27 40 29 26L28 12L35 11L33 22L38 30Q39 39 50 44Q47 54 32 55T14 44"/>
      <Pair><ellipse fill="#f1bb79" cx="21" cy="25" rx="3.2" ry="2"/></Pair>
      <circle fill="#83d5f4" cx="43" cy="32" r="4.6"/>
      <Face tongue blush={false}/>
    </>,
  },
  {
    breed: "roughCollie", sky: "#cadfeb", fur: "#b76a33", collar: "#87452f", tilt: -3,
    head: <>
      <path fill="#fff5df" d="M16 20Q7 25 4 45L10 42L6 54L18 52L12 59Q32 53 52 59L46 52L58 54L54 42L60 45Q57 25 48 20Z"/>
      <Pair>
        <path fill="#784229" d="M13 29L12 9Q13 4 24 10L28 19Z"/>
        <path fill="#392d2a" d="M12 10Q17 3 24 10L16 17Z"/>
      </Pair>
      <path d="M13 27Q13 12 32 12T51 27L55 39L49 37L52 46L42 43L32 53L22 43L12 46L15 37L9 39Z"/>
      <path fill="#fff6dc" d="M32 14L35 28Q36 35 44 40L39 51L32 55L25 51L20 40Q28 35 29 28Z"/>
      <Face eyes={9} y={29} nose={41} blush={false}/>
    </>,
  },
  {
    breed: "samoyed", sky: "#a8dbea", fur: "#fffef8", collar: "#3686a5", tilt: -4,
    head: <>
      <Pair>
        <path d="M9 28Q7 4 14 6L27 18Z"/>
        <path fill="#ffcfbf" d="M13 23L14 11L22 19Z"/>
      </Pair>
      <path d="M6 31Q7 13 27 13L24 10L32 12L39 9L38 13Q57 14 58 31L61 39L57 38Q58 46 48 50L51 52L39 53L32 56L25 53L13 52L16 50Q6 46 7 38L3 39Z"/>
      <path fill="#dceaf0" d="M7 38L16 46L14 42Q32 55 50 42L48 46L57 38Q55 55 32 55T7 38"/>
      <Face smile tongue/>
    </>,
  },
  {
    breed: "poodle", sky: "#efceec", fur: "#c37b4a", collar: "#99516b", tilt: 4,
    head: <>
      <Pair>
        <path fill="#965036" d="M21 17Q8 8 6 23Q-1 25 4 35Q-1 44 8 46Q12 53 20 45Z"/>
      </Pair>
      <rect x="13" y="15" width="38" height="38" rx="18"/>
      <path fill="#e19961" d="M11 22Q6 13 18 12Q21 4 28 8Q35 1 41 9Q53 7 51 18Q58 26 47 27Q42 31 38 25Q30 31 25 26Q18 31 11 22"/>
      <path fill="#f4bb83" d="M17 38Q21 33 27 35Q32 31 37 35Q50 34 49 44Q47 53 39 52Q32 57 25 52Q12 52 17 38"/>
      <Face eyes={10} nose={37} tongue/>
    </>,
  },
  {
    breed: "dalmatian", sky: "#f4da91", fur: "#fffaf2", collar: "#c34847", tilt: -5,
    head: <>
      <Pair><path fill="#363340" d="M23 14Q6 10 3 27Q-1 48 13 41L22 29Z"/></Pair>
      <path d="M10 29Q10 11 32 11T54 29L53 42Q51 54 32 54T11 42Z"/>
      <g fill="#363340">
        <path d="M36 29Q33 22 42 21Q52 21 51 31Q49 40 41 38Q34 37 36 29"/>
        <circle cx="24" cy="16" r="4.5"/><circle cx="15" cy="24" r="3.5"/>
        <circle cx="16" cy="45" r="4"/><circle cx="46" cy="47" r="3"/>
        <circle cx="30" cy="23" r="2.2"/>
      </g>
      <circle fill="#665d64" cx="43" cy="32" r="4.5"/>
      <Face nose={38} blush={false}/>
    </>,
  },
  {
    breed: "pug", sky: "#bce0d6", fur: "#ebbd87", collar: "#49736e", tilt: 4,
    head: <>
      <Pair><path fill="#463639" d="M26 15Q9 7 5 18Q0 32 10 34L22 28Z"/></Pair>
      <rect x="8" y="12" width="48" height="42" rx="19"/>
      <path d="M22 21Q32 16 42 21M27 24Q32 21 37 24" fill="none" stroke="#bd8c5c" strokeWidth="2" strokeLinecap="round"/>
      <Pair>
        <circle fill="#684941" cx="20" cy="33" r="8"/>
        <circle fill="#fff7e8" cx="20" cy="33" r="5"/>
      </Pair>
      <path fill="#49393b" d="M17 43Q19 32 32 32T47 43Q48 54 32 52T17 43"/>
      <ellipse fill="#997367" cx="32" cy="43" rx="10" ry="6"/>
      <Face eyes={12} y={33} tongue blush={false}/>
    </>,
  },
  {
    breed: "shiba", sky: "#ffccad", fur: "#d97130", collar: "#436654", tilt: 2,
    head: <>
      <Pair>
        <path d="M10 26L12 7Q14 3 26 16Z"/>
        <path fill="#7c3826" d="M14 21L15 12L21 18Z"/>
      </Pair>
      <path d="M9 28Q14 12 32 12T55 28L58 40Q56 52 32 54Q8 52 6 40Z"/>
      <path fill="#fff2d4" d="M6 36Q11 33 20 39Q32 27 44 39Q53 33 58 36Q59 51 32 54Q5 51 6 36"/>
      <Pair><ellipse fill="#ffdfa8" cx="22" cy="24" rx="3.5" ry="2.2"/></Pair>
      <Face smile nose={37}/>
    </>,
  },
  {
    breed: "dachshund", sky: "#e1d4c9", fur: "#503333", collar: "#a44840", tilt: -5,
    head: <>
      <Pair><path fill="#30252c" d="M23 16Q7 8 4 28L2 49Q2 59 13 54Q19 49 17 34Z"/></Pair>
      <path d="M13 30Q13 12 32 12T51 30Q51 47 38 52H26Q13 47 13 30"/>
      <Pair>
        <ellipse fill="#dc8849" cx="22" cy="25" rx="3.5" ry="2.4"/>
        <circle fill="#78504a" cx="22" cy="31" r="4.3"/>
      </Pair>
      <path fill="#d6834a" d="M16 40Q20 35 25 36Q32 31 39 36Q44 35 48 40Q42 55 32 55T16 40"/>
      <Face y={31} eyes={10} nose={40} blush={false}/>
    </>,
  },
] as const;

const sheepdogs = new Set<typeof dogs[number]["breed"]>([
  "borderCollie", "germanShepherd", "oldEnglish", "aussie", "roughCollie",
]);

// Assign the saved IDs before sorting the picker.
export const portraitOptions = [
  { breed: "logo", id: 0 },
  ...dogs.map(({ breed }, index) => ({ breed, id: index + 1 }))
    .sort((a, b) => Number(sheepdogs.has(b.breed)) - Number(sheepdogs.has(a.breed))),
] as const;

export function BotAvatar({ avatar = 0, className = "bot-avatar" }: { avatar?: number; className?: string }) {
  const dog = dogs[avatar - 1];
  if (!dog) return <img className={className} src={logo} alt="" />;
  return (
    <svg className={className} aria-hidden="true" viewBox="0 0 64 64" fill={dog.fur}>
      <rect width="64" height="64" fill={dog.sky}/>
      <path d="M11 66Q13 45 32 46T53 66"/>
      <path fill="#fff9ea" d="M20 65Q21 52 32 52T44 65"/>
      <path fill={dog.collar} d="M15 48Q32 55 49 48L47 55Q32 62 17 55Z"/>
      <circle cx="32" cy="58" r="4" fill="#ffbd4b" stroke="#ffedaf" strokeWidth="1.5"/>
      <g transform={`rotate(${dog.tilt} 32 32)`}>{dog.head}</g>
    </svg>
  );
}
