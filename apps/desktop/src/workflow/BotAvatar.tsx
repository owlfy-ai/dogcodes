const logo = new URL("../../src-tauri/icons/128x128.png", import.meta.url).href;

// Palette order is part of the stored profile. The original mark is portrait 0.
const coats = [
  ["#ffdeb0", "#e59947", "#fff4da", "#954927"],
  ["#c4dfef", "#394253", "#fffaf0", "#1f2532"],
  ["#cfebca", "#f3cb7e", "#fff0cd", "#ae6b36"],
  ["#ddd7fc", "#8994b1", "#fff8ef", "#44516e"],
  ["#ffd3ca", "#b26947", "#fff3dc", "#613827"],
];
export const portraitCount = coats.length + 1;

export function BotAvatar({ avatar = 0, className = "bot-avatar" }: { avatar?: number; className?: string }) {
  const coat = coats[avatar - 1];
  if (!coat) return <img className={className} src={logo} alt="" />;
  const [sky, fur, cream, ear] = coat;
  const floppy = avatar === 3 || avatar === 5;
  return (
    <svg className={className} aria-hidden="true" viewBox="0 0 64 64">
      <rect width="64" height="64" fill={sky} />
      <path fill={fur} d="M11 66Q13 45 32 46T53 66"/>
      <path fill={cream} d="M20 65Q21 52 32 52T44 65"/>
      <path fill={ear} d="M15 48Q32 55 49 48L47 55Q32 62 17 55Z"/>
      <circle cx="32" cy="58" r="4" fill="#ffbd4b" stroke="#ffedaf" strokeWidth="1.5"/>
      <g transform={avatar % 2 ? "rotate(-5 32 32)" : "rotate(4 32 32)"}>
        {[false,true].map(mirror => <g key={String(mirror)} transform={mirror ? "translate(64 0) scale(-1 1)" : undefined}>
          {floppy ? <path fill={ear} d="M21 15Q5 14 3 36Q2 48 14 44L25 25Z"/> : <>
            <path fill={fur} d="M10 34Q5 22 10 7Q13 3 27 18Z"/>
            <path fill={ear} d="M13 26Q10 20 13 12L22 20Z"/>
            <path fill="#f3a88e" d="M14 24L14 16L19 21Z"/>
          </>}
        </g>)}
        <path fill={fur} d="M10 29Q12 13 32 13Q52 13 54 29L56 39Q56 54 32 54T8 39Z"/>
        <path fill={cream} d={avatar === 4
          ? "M10 40Q12 13 28 26L32 33L36 26Q52 13 54 40Q52 54 32 54T10 40"
          : "M9 38Q26 40 29 21Q32 12 35 21Q38 40 55 38Q54 54 32 54T9 38"}/>
        {[21,43].map(x => <g key={x}>
          <ellipse fill="#292429" cx={x} cy="32" rx="2.75" ry="3.5"/>
          <circle fill="white" cx={x+.7} cy="30.7" r=".9"/>
          <ellipse fill="#f18f79" opacity=".6" cx={x===21?16:48} cy="39" rx="3.4" ry="1.9"/>
          {avatar===2 && <ellipse fill="#efc795" cx={x} cy="25" rx="3" ry="1.6"/>}
        </g>)}
        {avatar % 2 === 1 && <path fill="#ee8278" d="M28 43Q32 40 36 43V46A4 4 0 0 1 28 46Z"/>}
        <path d="M32 38V41M25 41Q28 46 32 41Q36 46 39 41" fill="none" stroke="#422e2b" strokeLinecap="round" strokeWidth="1.7"/>
        <path fill="#292429" d="M27.5 36Q28 33 32 34Q36 33 36.5 36Q36 39 32 40Q28 39 27.5 36"/>
      </g>
    </svg>
  );
}
