type
  /// Builds a string piece by piece. The methods that change it return the builder itself, so that
  /// calls can be chained. The positions count UTF-16 code units from 0, unlike those of a string.
  ///
  /// ```pascal
  /// uses System.SysUtils;
  ///
  /// var Builder := TStringBuilder.Create;
  /// try
  ///   Builder.Append('n = ').Append(42).Insert(0, '> ');
  ///   WriteLn(Builder.ToString); // => > n = 42
  /// finally
  ///   Builder.Free;
  /// end;
  /// ```
  TStringBuilder = class
  private
    // The content is FBuffer[1..FLength]. The FKept code units after it are what the capacity
    // keeps past the end (after a shrink, a clear, a removal); the positions after those, up to
    // the capacity, hold #0 and are not stored. With nothing kept, appending is
    // `FBuffer := FBuffer + ...`, which the VM does in place with room to spare.
    FBuffer: string;
    FLength: Integer;
    FCapacity: Integer;
    FKept: Integer;
    function GetCapacity: Integer;
    procedure SetCapacity(Value: Integer);
    procedure SetLengthValue(Value: Integer);
    function GetChar(Index: Integer): Char;
    procedure SetChar(Index: Integer; Value: Char);
    procedure CheckCharIndex(Index: Integer);
    function CapacityFor(Required: Int64): Integer;
    procedure SetText(Value: string);
    function Content: string;
  public
    constructor Create; overload;
    constructor Create(Capacity: Integer); overload;
    constructor Create(const Value: string); overload;
    function Append(const Value: string): TStringBuilder; overload;
    function Append(Value: Char): TStringBuilder; overload;
    function Append(Value: Integer): TStringBuilder; overload;
    function Append(Value: Int64): TStringBuilder; overload;
    /// Appends the number as `FloatToStr` writes it.
    function Append(Value: Double): TStringBuilder; overload;
    /// Appends `True` or `False`.
    function Append(Value: Boolean): TStringBuilder; overload;
    /// Appends `sLineBreak`.
    function AppendLine: TStringBuilder; overload;
    /// Appends `Value` and `sLineBreak`.
    function AppendLine(const Value: string): TStringBuilder; overload;
    /// Appends `Format(Fmt, Args)`.
    function AppendFormat(const Fmt: string; const Args: array of const): TStringBuilder;
    /// Inserts `Value` before the code unit at `Index`, or at the end when `Index` is `Length`.
    /// Raises `ERangeError` for any other index.
    function Insert(Index: Integer; const Value: string): TStringBuilder;
    /// Removes `RemoveLength` code units from `StartIndex` on. Raises `ERangeError` when they are
    /// not all within the content.
    function Remove(StartIndex, RemoveLength: Integer): TStringBuilder;
    /// Replaces every `OldValue`, with the same case, by `NewValue`. Raises `EAccessViolation` when
    /// `OldValue` is empty.
    function Replace(const OldValue, NewValue: string): TStringBuilder;
    /// Empties the builder and puts `Capacity` back to 16.
    function Clear: TStringBuilder;
    /// The content. Later changes of the builder do not change the string.
    function ToString: string; override;
    /// Setting it cuts the content, or extends it: with `#0`, or with what an earlier cut left in
    /// the capacity. Raises `ERangeError` when it is negative.
    property Length: Integer read FLength write SetLengthValue;
    /// The length up to which the builder grows without making room; it makes more on its own.
    /// Raises `ERangeError` when set below `Length`.
    property Capacity: Integer read GetCapacity write SetCapacity;
    /// The code unit at `Index`, from 0. Raises `ERangeError` outside the content.
    property Chars[Index: Integer]: Char read GetChar write SetChar; default;
  end;
