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
