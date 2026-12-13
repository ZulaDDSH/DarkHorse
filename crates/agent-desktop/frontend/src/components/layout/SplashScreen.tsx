export function SplashScreen({ fading }: { fading: boolean }) {
  return (
    <div
      aria-label="Launching DarkHorse Studio"
      className={`fixed inset-0 z-[100] flex flex-col items-center justify-center bg-[#141518] transition-opacity duration-300 ${
        fading ? "pointer-events-none opacity-0" : "opacity-100"
      }`}
    >
      <div className="rounded-2xl border border-[#2D313A] bg-[#202329] p-1.5">
        <img
          src="/darkhorse-logo.svg"
          alt="DarkHorse Studio"
          className="h-20 w-20 rounded-xl object-cover"
        />
      </div>
      <h1 className="mt-5 text-lg font-semibold tracking-tight text-[#ECEEF2]">
        DarkHorse Studio
      </h1>
      <p className="mt-1 text-[13px] text-[#9AA2B1]">Initializing workspace...</p>
    </div>
  );
}
