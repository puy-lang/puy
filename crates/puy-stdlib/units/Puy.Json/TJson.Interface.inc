type
  // The typed conversion of JSON (docs/spec/stdlib/Puy.Json/README.md 1): the code the
  // compiler generates for T writes and reads the JSON text directly, without a DOM between;
  // SerializeObject and DeserializeObject go through RTTI (TSerialRtti); ToJSONValue<T> and
  // FromJSONValue<T> convert with a DOM in place of the text.
  TJson = class sealed
  private
    class function OpenWriter(
      const Writer: TJsonTextWriter;
      const Options: TSerialOptions
    ): TJsonSerialWriter; static;
    class function ParseOptions(
      const Options: TSerialOptions;
      MaxBytes: Int64
    ): TJSONParseOptions; static;
    class function ReadValue<T>(const R: TJsonSerialReader): T; static;
  public
    class function Serialize<T>(const Value: T): string; overload; static;
    class function Serialize<T>(const Value: T; const Options: TSerialOptions): string;
        overload; static;
    class procedure SerializeStream<T>(const Value: T; const Stream: TStream); overload; static;
    class procedure SerializeStream<T>(
      const Value: T;
      const Stream: TStream;
      const Options: TSerialOptions
    ); overload; static;
    class function Deserialize<T>(const S: string): T; overload; static;
    class function Deserialize<T>(const S: string; const Options: TSerialOptions): T;
        overload; static;
    class function DeserializeStream<T>(const Stream: TStream): T; overload; static;
    class function DeserializeStream<T>(
      const Stream: TStream;
      const Options: TSerialOptions;
      MaxBytes: Int64 = 0
    ): T; overload; static;
    class function SerializeObject(const Obj: TObject): string; overload; static;
    class function SerializeObject(const Obj: TObject; const Options: TSerialOptions): string;
        overload; static;
    class function DeserializeObject(const S: string; AClass: TClass): TObject; overload; static;
    class function DeserializeObject(
      const S: string;
      AClass: TClass;
      const Options: TSerialOptions
    ): TObject; overload; static;
    class function ToJSONValue<T>(const Value: T): TJSONValue; overload; static;
    class function ToJSONValue<T>(const Value: T; const Options: TSerialOptions): TJSONValue;
        overload; static;
    class function FromJSONValue<T>(const Value: TJSONValue): T; overload; static;
    class function FromJSONValue<T>(const Value: TJSONValue; const Options: TSerialOptions): T;
        overload; static;
  end;
