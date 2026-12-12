const
  // What TOML can hold (docs/spec/stdlib/Puy.Toml/README.md 5.1): a null member is left out
  TomlShapes = [
    TSerialShape.ssNested,
    TSerialShape.ssArray,
    TSerialShape.ssMap,
    TSerialShape.ssNull
  ];

type
  TToml = class sealed
  private
    class function ReadValue<T>(const R: TTomlSerialReader): T; static;
    class function ParseForReading(const S: string): TTomlTable; static;
  public
    class function Parse(const S: string): TTomlTable; static;
    class function Load(const Path: string): TTomlTable; static;
    class function Serialize<T>(const Value: T): string; overload; static;
    class function Serialize<T>(const Value: T; const Options: TSerialOptions): string; overload;
        static;
    class function Deserialize<T>(const S: string): T; overload; static;
    class function Deserialize<T>(const S: string; const Options: TSerialOptions): T; overload;
        static;
    class function ToTable<T>(const Value: T): TTomlTable; overload; static;
    class function ToTable<T>(const Value: T; const Options: TSerialOptions): TTomlTable;
        overload; static;
    class function FromTable<T>(const Table: TTomlTable): T; overload; static;
    class function FromTable<T>(const Table: TTomlTable; const Options: TSerialOptions): T;
        overload; static;
  end;
