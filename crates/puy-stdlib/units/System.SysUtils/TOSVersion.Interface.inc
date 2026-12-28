type
  // docs/spec/stdlib/System.SysUtils/TOSVersion.md
  /// The OS and the CPU the program runs on. The compiled program is the same on every target, so
  /// check the platform with these at run time: there are no conditional symbols for the OS.
  TOSVersion = record
  public
    type
      /// The CPU architecture. `arWasm32` and `arOther` are Puy's.
      TArchitecture = (arIntelX86, arIntelX64, arARM32, arARM64, arWasm32, arOther);
      /// The kind of OS. `pfWasi`, `pfBrowser` and `pfEmbedded` are Puy's: `pfEmbedded` is a host
      /// that gives no OS information, or an OS without a name here. `pfWinRT` is never returned.
      TPlatform = (
        pfWindows,
        pfMacOS,
        pfiOS,
        pfAndroid,
        pfWinRT,
        pfLinux,
        pfWasi,
        pfBrowser,
        pfEmbedded
      );
  private
    class var
      FLoaded: Boolean;
    class var
      FArchitecture: TArchitecture;
    class var
      FPlatform: TPlatform;
    class var
      FArchName: string;
    class var
      FName: string;
    class var
      FMajor: Integer;
    class var
      FMinor: Integer;
    class var
      FBuild: Integer;
    class procedure Load; static;
    class function GetArchitecture: TArchitecture; static;
    class function GetPlatform: TPlatform; static;
    class function GetName: string; static;
    class function GetMajor: Integer; static;
    class function GetMinor: Integer; static;
    class function GetBuild: Integer; static;
    class function GetServicePackMajor: Integer; static;
    class function GetServicePackMinor: Integer; static;
  public
    class property Architecture: TArchitecture read GetArchitecture;
    class property Platform: TPlatform read GetPlatform;
    /// The name for people to read, on Linux that of the distribution; empty when it is not known.
    class property Name: string read GetName;
    /// The version, on Linux that of the kernel; 0 when it is not known, as `Minor` and `Build`.
    class property Major: Integer read GetMajor;
    class property Minor: Integer read GetMinor;
    class property Build: Integer read GetBuild;
    /// Always 0.
    class property ServicePackMajor: Integer read GetServicePackMajor;
    /// Always 0.
    class property ServicePackMinor: Integer read GetServicePackMinor;
    /// Whether the version is at least the one given.
    class function Check(AMajor: Integer): Boolean; overload; static;
    class function Check(AMajor, AMinor: Integer): Boolean; overload; static;
    class function Check(AMajor, AMinor, AServicePackMajor: Integer): Boolean; overload; static;
    /// Such as `Ubuntu 24.04 LTS 6.8.0 (x86_64)`.
    class function ToString: string; static;
  end;
