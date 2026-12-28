type
  // docs/spec/stdlib/System.Classes/Readers.md
  /// The base of the readers of text. `TStreamReader` is the one for files and other streams.
  /// Reference counted.
  TTextReader = class(TRefObject)
  public
    /// Ends the reading; any later read raises `EStreamError`.
    procedure Close; virtual; abstract;
    /// The code unit of the next character without reading it; -1 at the end.
    function Peek: Integer; virtual; abstract;
    /// Reads the next character and returns its code unit; -1 at the end. A character beyond U+FFFF
    /// comes in two reads.
    function Read: Integer; overload; virtual; abstract;
    /// Reads at most `Count` characters into `Buffer` from `Buffer[Index]` on, and returns how
    /// many: 0 only at the end, or when `Count` is 0. Raises `ERangeError` when `Buffer` does not
    /// have room for them.
    function Read(var Buffer: TArray<Char>; Index, Count: Integer): Integer; overload; virtual;
        abstract;
    /// `Read` that goes on until `Buffer` has `Count` more characters or the end is reached.
    function ReadBlock(var Buffer: TArray<Char>; Index, Count: Integer): Integer;
    /// The characters up to the next line break (CR LF, LF or CR), without it. Empty at the end
    /// too: ask `EndOfStream` of the `TStreamReader` first. A line break at the end of the text
    /// starts no further line.
    function ReadLine: string; virtual; abstract;
    /// All the characters that are left.
    function ReadToEnd: string; virtual; abstract;
  end;

  /// The base of the writers of text. `TStreamWriter` is the one for files and other streams. A
  /// descendant overrides `Close`, `Flush` and `Write` of a string, which the others use. Reference
  /// counted.
  TTextWriter = class(TRefObject)
  private
    FNewLine: string;
  public
    /// `NewLine` is `sLineBreak`, LF on every target.
    constructor Create;
    /// Writes what is buffered and ends the writing; any later write raises `EStreamError`.
    procedure Close; virtual; abstract;
    /// Writes what is buffered.
    procedure Flush; virtual; abstract;
    procedure Write(const Value: string); overload; virtual; abstract;
    /// Writes `True` or `False`.
    procedure Write(Value: Boolean); overload;
    procedure Write(Value: Char); overload;
    procedure Write(const Value: TArray<Char>); overload;
    /// Writes `Count` characters from `Value[Index]` on. Raises `ERangeError` when they are not all
    /// in `Value`.
    procedure Write(const Value: TArray<Char>; Index, Count: Integer); overload;
    procedure Write(Value: Integer); overload;
    procedure Write(Value: Cardinal); overload;
    procedure Write(Value: Int64); overload;
    procedure Write(Value: UInt64); overload;
    procedure Write(Value: Single); overload;
    /// Writes the number as `FloatToStr` does, with `.` whatever the locale of the OS.
    procedure Write(Value: Double); overload;
    /// Writes `Value.ToString`.
    procedure Write(const Value: TObject); overload;
    /// Writes `NewLine`.
    procedure WriteLine; overload;
    /// Writes the value as `Write` does, then `NewLine`.
    procedure WriteLine(const Value: string); overload;
    procedure WriteLine(Value: Boolean); overload;
    procedure WriteLine(Value: Char); overload;
    procedure WriteLine(const Value: TArray<Char>); overload;
    procedure WriteLine(const Value: TArray<Char>; Index, Count: Integer); overload;
    procedure WriteLine(Value: Integer); overload;
    procedure WriteLine(Value: Cardinal); overload;
    procedure WriteLine(Value: Int64); overload;
    procedure WriteLine(Value: UInt64); overload;
    procedure WriteLine(Value: Single); overload;
    procedure WriteLine(Value: Double); overload;
    procedure WriteLine(const Value: TObject); overload;
    /// What `WriteLine` writes after the value.
    property NewLine: string read FNewLine write FNewLine;
  end;

  /// Reads the text of a stream or a file. It reads ahead, so the position of the stream is past
  /// what was read. The stream lives as long as the reader; `Close` closes both, and dropping the
  /// reader alone leaves the stream open for its other owners.
  ///
  /// ```pascal
  /// uses System.Classes;
  ///
  /// var Stream := TStringStream.Create('one'#10'two');
  /// var Reader := TStreamReader.Create(Stream);
  /// while not Reader.EndOfStream do
  ///   WriteLn(Reader.ReadLine);
  /// // => one
  /// // => two
  /// ```
  TStreamReader = class(TTextReader)
  private
    FStream: TStream;
    FEncoding: TEncoding;
    FDetectBOM: Boolean;
    // The bytes read: FByteCount of them at the start are not decoded yet (a character cut by
    // the end of a read)
    FBytes: TBytes;
    FByteCount: Integer;
    // The text decoded and not read yet: from FTextPos to its end
    FText: string;
    FTextPos: Integer;
    // Whether the byte order mark was looked for, and whether the stream has no more bytes
    FStarted: Boolean;
    FEnded: Boolean;
    procedure Init(
      const Stream: TStream;
      Encoding: TEncoding;
      DetectBOM: Boolean;
      BufferSize: Integer
    );
    procedure CheckOpen;
    function ReadMore: Boolean;
    function Fill: Boolean;
    function GetEndOfStream: Boolean;
  public
    /// Reads UTF-8, or what a byte order mark at the start tells (UTF-8 or UTF-16). The mark is
    /// left out. Raises `EArgumentException` for a `nil` stream.
    constructor Create(const Stream: TStream); overload;
    /// With `DetectBOM`, as the constructor with only a stream. Without it, reads UTF-8 and does
    /// not look for a byte order mark, which then stays in the text as U+FEFF.
    constructor Create(const Stream: TStream; DetectBOM: Boolean); overload;
    /// Reads text in `Encoding` (`nil`: `TEncoding.Default`, UTF-8 without a byte order mark).
    /// Without `DetectBOM`, only the byte order mark of `Encoding` itself is left out, so that of
    /// UTF-8 only with `TEncoding.UTF8`; with it, a mark of UTF-8 or UTF-16 at the start chooses
    /// the encoding instead. The reader does not free the encoding.
    constructor Create(
      const Stream: TStream;
      Encoding: TEncoding;
      DetectBOM: Boolean = False;
      BufferSize: Integer = 4096
    ); overload;
    /// Opens a file and reads it as the constructor with a stream does. Raises `EFOpenError` when
    /// it cannot be opened.
    constructor Create(const FileName: string); overload;
    constructor Create(const FileName: string; DetectBOM: Boolean); overload;
    constructor Create(
      const FileName: string;
      Encoding: TEncoding;
      DetectBOM: Boolean = False;
      BufferSize: Integer = 4096
    ); overload;
    /// Closes the reader and its stream.
    procedure Close; override;
    /// Forgets what was read ahead. Call it after moving the position of `BaseStream`.
    procedure DiscardBufferedData;
    function Peek: Integer; override;
    function Read: Integer; overload; override;
    function Read(var Buffer: TArray<Char>; Index, Count: Integer): Integer; overload; override;
    function ReadLine: string; override;
    function ReadToEnd: string; override;
    /// The stream; `nil` once the reader is closed.
    property BaseStream: TStream read FStream;
    /// The encoding of the text. The byte order mark chooses it at the first read.
    property CurrentEncoding: TEncoding read FEncoding;
    /// Whether all the text was read. Waits for more bytes when it has none at hand.
    property EndOfStream: Boolean read GetEndOfStream;
  end;

  /// Writes text to a stream or a file. The stream lives as long as the writer; `Close` writes what
  /// is buffered and closes both. Dropping the last reference writes what is buffered too, and
  /// raises where that happens if it fails; `Close` lets you choose the place.
  ///
  /// The byte order mark of the encoding is written first when the stream is at its start, and
  /// always when it cannot seek: `TEncoding.UTF8` has one, the default does not.
  ///
  /// ```pascal no-run
  /// uses System.Classes;
  ///
  /// var Writer := TStreamWriter.Create('app.log', True);
  /// Writer.WriteLine('started');
  /// Writer.Close;
  /// ```
  TStreamWriter = class(TTextWriter)
  private
    FStream: TStream;
    FEncoding: TEncoding;
    FAutoFlush: Boolean;
    FBufferSize: Integer;
    // The text written and not yet in the stream
    FBuffer: string;
    procedure Init(
      const Stream: TStream;
      Encoding: TEncoding;
      BufferSize: Integer;
      AutoFlush: Boolean
    );
    procedure CheckOpen;
    procedure WriteBuffer(All: Boolean);
  public
    /// Writes UTF-8 without a byte order mark, each `Write` at once (`AutoFlush`). Raises
    /// `EArgumentException` for a `nil` stream.
    constructor Create(const Stream: TStream); overload;
    /// Writes text in `Encoding` (`nil`: UTF-8 without a byte order mark), each `Write` at once
    /// (`AutoFlush`). The writer does not free the encoding.
    constructor Create(const Stream: TStream; Encoding: TEncoding; BufferSize: Integer = 4096);
        overload;
    /// Creates a file, or empties an existing one; with `Append`, writes at its end. Writes UTF-8
    /// without a byte order mark, and buffers the text: `AutoFlush` is `False`. Raises
    /// `EFCreateError` or `EFOpenError` when the file cannot be opened.
    constructor Create(const FileName: string; Append: Boolean = False); overload;
    constructor Create(
      const FileName: string;
      Append: Boolean;
      Encoding: TEncoding;
      BufferSize: Integer = 4096
    ); overload;
    /// Writes what is buffered.
    destructor Destroy; override;
    /// Writes what is buffered and closes the stream.
    procedure Close; override;
    /// Writes the buffered text to the stream.
    procedure Flush; override;
    procedure Write(const Value: string); overload; override;
    /// Whether each `Write` reaches the stream at once. Otherwise the text waits until there are
    /// `BufferSize` characters, `Flush`, `Close` or the end of the writer.
    property AutoFlush: Boolean read FAutoFlush write FAutoFlush;
    /// The stream; `nil` once the writer is closed.
    property BaseStream: TStream read FStream;
    property Encoding: TEncoding read FEncoding;
  end;

  /// Reads values from a stream in the form `TBinaryWriter` writes: numbers in their bytes,
  /// little-endian on every target, strings with their length before them, characters in the
  /// encoding. The stream lives as long as the reader; `Close` closes both.
  ///
  /// The methods that read one value raise `EReadError` when the stream ends first.
  TBinaryReader = class(TRefObject)
  private
    FStream: TStream;
    FEncoding: TEncoding;
    // Characters decoded and not read yet (the low surrogate of a pair, the rest of an invalid
    // sequence)
    FPending: string;
    procedure Init(const Stream: TStream; AEncoding: TEncoding);
    procedure CheckOpen;
    function ReadCharCode(Peeking: Boolean): Integer;
    function Read7BitEncodedInt: Integer;
  public
    /// Characters and strings are in `AEncoding` (`nil`: UTF-8), which the reader does not free.
    /// Raises `EArgumentException` for a `nil` stream.
    constructor Create(const Stream: TStream; AEncoding: TEncoding = nil); overload;
    /// Opens a file to read. Raises `EFOpenError` when it cannot be opened.
    constructor Create(const FileName: string; AEncoding: TEncoding = nil); overload;
    /// Closes the reader and its stream. Any later read raises `EStreamError`.
    procedure Close; virtual;
    /// The code unit of the next character without reading it; -1 at the end. Always -1 when the
    /// stream cannot seek, so it does not tell the end of one.
    function PeekChar: Integer; virtual;
    /// Reads the next character and returns its code unit; -1 at the end.
    function Read: Integer; overload; virtual;
    /// Reads at most `Count` characters into `Buffer` from `Buffer[Index]` on, and returns how
    /// many.
    function Read(var Buffer: TArray<Char>; Index, Count: Integer): Integer; overload; virtual;
    /// Reads at most `Count` bytes into `Buffer` from `Buffer[Index]` on, and returns how many, as
    /// `TStream.Read`.
    function Read(var Buffer: TBytes; Index, Count: Integer): Integer; overload; virtual;
    /// Reads one byte: `False` for 0, `True` for any other.
    function ReadBoolean: Boolean; virtual;
    function ReadByte: Byte; virtual;
    function ReadSByte: ShortInt; virtual;
    function ReadShortInt: ShortInt; virtual;
    function ReadInt16: SmallInt; virtual;
    function ReadSmallInt: SmallInt; virtual;
    function ReadUInt16: Word; virtual;
    function ReadWord: Word; virtual;
    function ReadInt32: Integer; virtual;
    function ReadInteger: Integer; virtual;
    function ReadUInt32: Cardinal; virtual;
    function ReadCardinal: Cardinal; virtual;
    function ReadInt64: Int64; virtual;
    function ReadUInt64: UInt64; virtual;
    function ReadSingle: Single; virtual;
    function ReadDouble: Double; virtual;
    /// Reads one character of the encoding. A character beyond U+FFFF comes in two reads.
    function ReadChar: Char; virtual;
    /// Reads a string as `TBinaryWriter` writes it: its length in bytes in groups of 7 bits, the
    /// lowest first, then its bytes in the encoding. Raises `EStreamError` when that is not a
    /// length.
    function ReadString: string; virtual;
    /// Reads at most `Count` bytes: fewer at the end of the stream, without an error.
    function ReadBytes(Count: Integer): TBytes; virtual;
    /// Reads at most `Count` characters: fewer at the end of the stream, without an error.
    function ReadChars(Count: Integer): TArray<Char>; virtual;
    /// The stream; `nil` once the reader is closed.
    property BaseStream: TStream read FStream;
  end;

  /// Writes values to a stream in the form `TBinaryReader` reads: numbers in their bytes,
  /// little-endian on every target. The stream lives as long as the writer; `Close` closes both.
  ///
  /// ```pascal
  /// uses System.Classes;
  ///
  /// var Stream := TMemoryStream.Create;
  /// var Writer := TBinaryWriter.Create(Stream);
  /// Writer.Write(258);
  /// Writer.Write('hi');
  /// WriteLn(Stream.Size); // => 7
  ///
  /// Stream.Position := 0;
  /// var Reader := TBinaryReader.Create(Stream);
  /// WriteLn(Reader.ReadInt32, ' ', Reader.ReadString); // => 258 hi
  /// ```
  TBinaryWriter = class(TRefObject)
  private
    FStream: TStream;
    FEncoding: TEncoding;
    procedure Init(const Stream: TStream; AEncoding: TEncoding);
    procedure CheckOpen;
    procedure WriteBytes(const Bytes: TBytes);
    procedure Write7BitEncodedInt(Value: Integer);
  public
    /// Characters and strings are written in `AEncoding` (`nil`: UTF-8), which the writer does not
    /// free. Raises `EArgumentException` for a `nil` stream.
    constructor Create(const Stream: TStream; AEncoding: TEncoding = nil); overload;
    /// Creates a file, or empties an existing one; with `Append`, writes at its end. Raises
    /// `EFCreateError` or `EFOpenError` when it cannot be opened.
    constructor Create(
      const FileName: string;
      Append: Boolean = False;
      AEncoding: TEncoding = nil
    ); overload;
    /// Closes the writer and its stream. Any later write raises `EStreamError`.
    procedure Close; virtual;
    /// Does nothing: every `Write` reaches the stream at once.
    procedure Flush; virtual;
    /// Moves the position of the stream and returns the new one.
    function Seek(Offset: Integer; Origin: TSeekOrigin): Int64; virtual;
    procedure Write(Value: Boolean); overload; virtual;
    procedure Write(Value: Byte); overload; virtual;
    procedure Write(Value: ShortInt); overload; virtual;
    procedure Write(Value: SmallInt); overload; virtual;
    procedure Write(Value: Word); overload; virtual;
    procedure Write(Value: Integer); overload; virtual;
    procedure Write(Value: Cardinal); overload; virtual;
    procedure Write(Value: Int64); overload; virtual;
    procedure Write(Value: UInt64); overload; virtual;
    procedure Write(Value: Single); overload; virtual;
    procedure Write(Value: Double); overload; virtual;
    /// Writes the character in the encoding. Write the two halves of a character beyond U+FFFF
    /// together, as a string or an array: one alone becomes U+FFFD in UTF-8.
    procedure Write(Value: Char); overload; virtual;
    /// Writes the length of the string in bytes, in groups of 7 bits (one byte up to 127), then its
    /// bytes in the encoding. `TStream.WriteText` writes the text alone.
    procedure Write(const Value: string); overload; virtual;
    /// Writes the bytes, without their number.
    procedure Write(const Value: TBytes); overload; virtual;
    procedure Write(const Value: TBytes; Index, Count: Integer); overload; virtual;
    /// Writes the characters in the encoding, without their number.
    procedure Write(const Value: TArray<Char>); overload; virtual;
    procedure Write(const Value: TArray<Char>; Index, Count: Integer); overload; virtual;
    /// The stream; `nil` once the writer is closed.
    property BaseStream: TStream read FStream;
  end;
