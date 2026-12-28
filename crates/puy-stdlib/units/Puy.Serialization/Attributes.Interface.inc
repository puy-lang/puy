type
  // The attributes of the conversion (docs/spec/stdlib/Puy.Serialization/README.md 4.1). Each
  // constructor only keeps its arguments, so that the arguments the compiler reads where an
  // attribute is written and the properties of the instance RTTI makes are the same values.

  SerialNameAttribute = class sealed(TCustomAttribute)
  private
    FName: string;
  public
    constructor Create(const AName: string);
    property Name: string read FName;
  end;

  JsonNameAttribute = class sealed(TCustomAttribute)
  private
    FName: string;
  public
    constructor Create(const AName: string);
    property Name: string read FName;
  end;

  TomlNameAttribute = class sealed(TCustomAttribute)
  private
    FName: string;
  public
    constructor Create(const AName: string);
    property Name: string read FName;
  end;

  CsvNameAttribute = class sealed(TCustomAttribute)
  private
    FName: string;
  public
    constructor Create(const AName: string);
    property Name: string read FName;
  end;

  EnvNameAttribute = class sealed(TCustomAttribute)
  private
    FName: string;
  public
    constructor Create(const AName: string);
    property Name: string read FName;
  end;

  XmlNameAttribute = class sealed(TCustomAttribute)
  private
    FName: string;
  public
    constructor Create(const AName: string);
    property Name: string read FName;
  end;

  YamlNameAttribute = class sealed(TCustomAttribute)
  private
    FName: string;
  public
    constructor Create(const AName: string);
    property Name: string read FName;
  end;

  SerialIgnoreAttribute = class sealed(TCustomAttribute);

  RequiredAttribute = class sealed(TCustomAttribute);

  SerialOmitDefaultAttribute = class sealed(TCustomAttribute);

  DenyUnknownKeysAttribute = class sealed(TCustomAttribute);

  SerialAsOrdinalAttribute = class sealed(TCustomAttribute);

  SerialNamingAttribute = class sealed(TCustomAttribute)
  private
    FNaming: TSerialNaming;
  public
    constructor Create(ANaming: TSerialNaming);
    property Naming: TSerialNaming read FNaming;
  end;

  // The classes listed, without the nil ones; more than eight take more than one attribute.
  SerialSubtypesAttribute = class sealed(TCustomAttribute)
  private
    FTypes: TArray<TClass>;
  public
    constructor Create(
      C1: TClass;
      C2: TClass = nil;
      C3: TClass = nil;
      C4: TClass = nil;
      C5: TClass = nil;
      C6: TClass = nil;
      C7: TClass = nil;
      C8: TClass = nil
    );
    property Types: TArray<TClass> read FTypes;
  end;

  SerialTypeKeyAttribute = class sealed(TCustomAttribute)
  private
    FKey: string;
  public
    constructor Create(const AKey: string);
    property Key: string read FKey;
  end;

  SerialTypeNameAttribute = class sealed(TCustomAttribute)
  private
    FName: string;
  public
    constructor Create(const AName: string);
    property Name: string read FName;
  end;
