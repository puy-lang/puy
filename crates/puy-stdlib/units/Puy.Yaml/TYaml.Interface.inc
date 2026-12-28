const
  // What YAML can hold (docs/spec/stdlib/Puy.Yaml/README.md 5.1)
  YamlShapes = [
    TSerialShape.ssNested,
    TSerialShape.ssArray,
    TSerialShape.ssMap,
    TSerialShape.ssNull
  ];

type
  TYaml = class sealed
  private
    class function ReadValue<T>(const R: TYamlSerialReader): T; static;
    class function ParseForReading(
      const S: string;
      Version: TYamlVersion;
      Single: Boolean
    ): TYamlSequence; static;
  public
    class function Parse(
      const S: string;
      Version: TYamlVersion = TYamlVersion.yv12
    ): TYamlValue; static;
    class function ParseAll(
      const S: string;
      Version: TYamlVersion = TYamlVersion.yv12
    ): TArray<TYamlValue>; static;
    class function Load(
      const Path: string;
      Version: TYamlVersion = TYamlVersion.yv12
    ): TYamlValue; static;
    class function LoadAll(
      const Path: string;
      Version: TYamlVersion = TYamlVersion.yv12
    ): TArray<TYamlValue>; static;
    // The documents, each after a line ---
    class function WriteAll(const Documents: TArray<TYamlValue>): string; static;
    class function Serialize<T>(const Value: T): string; overload; static;
    class function Serialize<T>(const Value: T; const Options: TSerialOptions): string; overload;
        static;
    // The values as documents, each after a line ---
    class function SerializeAll<T>(const Values: TArray<T>): string; overload; static;
    class function SerializeAll<T>(
      const Values: TArray<T>;
      const Options: TSerialOptions
    ): string; overload; static;
    class function Deserialize<T>(
      const S: string;
      Version: TYamlVersion = TYamlVersion.yv12
    ): T; overload; static;
    class function Deserialize<T>(
      const S: string;
      const Options: TSerialOptions;
      Version: TYamlVersion = TYamlVersion.yv12
    ): T; overload; static;
    // The value of each document of S
    class function DeserializeAll<T>(
      const S: string;
      Version: TYamlVersion = TYamlVersion.yv12
    ): TArray<T>; overload; static;
    class function DeserializeAll<T>(
      const S: string;
      const Options: TSerialOptions;
      Version: TYamlVersion = TYamlVersion.yv12
    ): TArray<T>; overload; static;
    class function ToYamlValue<T>(const Value: T): TYamlValue; overload; static;
    class function ToYamlValue<T>(const Value: T; const Options: TSerialOptions): TYamlValue;
        overload; static;
    class function FromYamlValue<T>(const Value: TYamlValue): T; overload; static;
    class function FromYamlValue<T>(const Value: TYamlValue; const Options: TSerialOptions): T;
        overload; static;
  end;
