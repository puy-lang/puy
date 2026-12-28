type
  // The attributes of the arguments (docs/spec/stdlib/Puy.CommandLine/README.md 3). Each
  // constructor only keeps its arguments.

  HelpAttribute = class sealed(TCustomAttribute)
  private
    FText: string;
  public
    constructor Create(const AText: string);
    property Text: string read FText;
  end;

  VersionAttribute = class sealed(TCustomAttribute)
  private
    FVersion: string;
  public
    constructor Create(const AVersion: string);
    property Version: string read FVersion;
  end;

  PositionalAttribute = class sealed(TCustomAttribute)
  end;

  // On a member that takes repeated values: it takes the arguments after `--`, and no other
  // positional argument does. On a Boolean: whether `--` was given.
  AfterDoubleDashAttribute = class sealed(TCustomAttribute)
  end;

  ShortAttribute = class sealed(TCustomAttribute)
  private
    FName: Char;
  public
    constructor Create(AName: Char);
    property Name: Char read FName;
  end;

  ArgNameAttribute = class sealed(TCustomAttribute)
  private
    FName: string;
  public
    constructor Create(const AName: string);
    property Name: string read FName;
  end;

  ValueNameAttribute = class sealed(TCustomAttribute)
  private
    FName: string;
  public
    constructor Create(const AName: string);
    property Name: string read FName;
  end;

  CountAttribute = class sealed(TCustomAttribute)
  end;

  // The values a number takes, both ends included; one argument is the least value. Low(Int64)
  // and High(Int64), or the infinities, stand for no bound.
  RangeAttribute = class sealed(TCustomAttribute)
  private
    FIsReal: Boolean;
    FIntMin: Int64;
    FIntMax: Int64;
    FRealMin: Double;
    FRealMax: Double;
  public
    constructor Create(AMin: Int64); overload;
    constructor Create(AMin, AMax: Int64); overload;
    constructor Create(AMin: Double); overload;
    constructor Create(AMin, AMax: Double); overload;
  end;
