type
  // Whole tables (docs/spec/stdlib/Puy.Csv/README.md 3, 4): the rows as arrays of strings, or
  // each row as a record or a class through the code the compiler generates for T.
  TCsv = class sealed
  private
    // The columns of T: the keys written for the value made from no fields
    class function Columns<T>(const Options: TSerialOptions): TArray<string>; static;
    class function ReadRows<T>(const Reader: TCsvReader): TArray<T>; static;
    class procedure WriteRows<T>(const Rows: TArray<T>; const Writer: TCsvWriter); static;
    class function ReadRowsOf(const Reader: TCsvReader): TArray<TArray<string>>; static;
    class function NoHeader(const Options: TCsvOptions): TCsvOptions; static;
  public
    // Every row, the first one too (Options.HasHeader is not looked at)
    class function ReadTable(const S: string): TArray<TArray<string>>; overload; static;
    class function ReadTable(
      const S: string;
      const Options: TCsvOptions
    ): TArray<TArray<string>>; overload; static;
    class function ReadTableStream(const Stream: TStream): TArray<TArray<string>>; overload;
        static;
    class function ReadTableStream(
      const Stream: TStream;
      const Options: TCsvOptions
    ): TArray<TArray<string>>; overload; static;
    class function WriteTable(const Rows: TArray<TArray<string>>): string; overload; static;
    class function WriteTable(
      const Rows: TArray<TArray<string>>;
      const Options: TCsvOptions
    ): string; overload; static;
    // Each row (after the header) as one T, a record or a class
    class function ReadAll<T>(const S: string): TArray<T>; overload; static;
    class function ReadAll<T>(const S: string; const Options: TCsvOptions): TArray<T>; overload;
        static;
    class function ReadAllStream<T>(const Stream: TStream): TArray<T>; overload; static;
    class function ReadAllStream<T>(
      const Stream: TStream;
      const Options: TCsvOptions
    ): TArray<T>; overload; static;
    class function WriteAll<T>(const Rows: TArray<T>): string; overload; static;
    class function WriteAll<T>(const Rows: TArray<T>; const Options: TCsvOptions): string;
        overload; static;
    class procedure WriteAllStream<T>(const Rows: TArray<T>; const Stream: TStream); overload;
        static;
    class procedure WriteAllStream<T>(
      const Rows: TArray<T>;
      const Stream: TStream;
      const Options: TCsvOptions
    ); overload; static;
  end;

const
  // What a CSV row holds (docs/spec/stdlib/Puy.Serialization/README.md 7.3): values that may
  // be absent, no nested objects, arrays or maps
  CsvShapes = [TSerialShape.ssNull];
