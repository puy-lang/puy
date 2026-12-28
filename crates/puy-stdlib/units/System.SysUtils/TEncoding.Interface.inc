type
  /// Bytes, one byte per element: the same type as `TArray<Byte>`.
  TBytes = TArray<Byte>;

  // docs/spec/stdlib/System.SysUtils/TEncoding.md
  /// Converts between strings and bytes. The standard encodings (`TEncoding.UTF8` and the other
  /// class properties) belong to the unit: do not free them. One made by `GetEncoding` or `Clone`
  /// belongs to the caller, who frees it.
  ///
  /// ```pascal
  /// uses System.SysUtils;
  ///
  /// var Bytes := TEncoding.UTF8.GetBytes('naïve');
  /// WriteLn(Length(Bytes));                    // => 6
  /// WriteLn(TEncoding.UTF8.GetString(Bytes));  // => naïve
  /// ```
  TEncoding = class
  private
    class var
      FUTF8: TEncoding;
    class var
      FUTF8Strict: TEncoding;
    class var
      FDefault: TEncoding;
    class var
      FUnicode: TEncoding;
    class var
      FBigEndianUnicode: TEncoding;
    class var
      FASCII: TEncoding;
      FLatin1: TEncoding;
    class function GetUTF8: TEncoding; static;
    class function GetUTF8Strict: TEncoding; static;
    class function GetDefault: TEncoding; static;
    class function GetUnicode: TEncoding; static;
    class function GetBigEndianUnicode: TEncoding; static;
    class function GetASCII: TEncoding; static;
    class function GetLatin1: TEncoding; static;
    class procedure FreeStandard; static;
    // The conversions of each encoding
    function Encode(const S: string): TBytes; virtual; abstract;
    function Decode(const Bytes: TBytes; Index, Count: Integer): string; virtual; abstract;
    function GetCodePage: Cardinal; virtual; abstract;
    function GetEncodingName: string; virtual; abstract;
    function GetIsSingleByte: Boolean; virtual;
  public
    /// A new encoding with the same settings, which the caller frees.
    function Clone: TEncoding; virtual; abstract;
    /// The byte order mark, empty for `Default`, `ASCII` and `Latin1`. `GetBytes` and `GetString`
    /// neither write nor skip it.
    function GetPreamble: TBytes; virtual; abstract;
    /// The bytes of `S`, without a byte order mark. What the encoding cannot write is replaced: an
    /// unpaired surrogate by U+FFFD in UTF-8, a character outside the set by `?` in `ASCII` and
    /// `Latin1`. `UTF8Strict` raises `EEncodingError` instead.
    function GetBytes(const S: string): TBytes;
    /// `Length(GetBytes(S))`.
    function GetByteCount(const S: string): Integer;
    /// The string that `Bytes` encode. A byte order mark at the start is kept as U+FEFF: skip what
    /// `GetBufferEncoding` returns. Invalid bytes become U+FFFD (`?` in `ASCII`); `UTF8Strict`
    /// raises `EEncodingError` instead.
    function GetString(const Bytes: TBytes): string; overload;
    /// The string that `ByteCount` bytes from `Bytes[ByteIndex]` encode. Raises `EEncodingError`
    /// when they are not all within `Bytes`.
    function GetString(const Bytes: TBytes; ByteIndex, ByteCount: Integer): string; overload;
    /// `Length(GetString(Bytes))`.
    function GetCharCount(const Bytes: TBytes): Integer;
    /// The bytes of `Source` as those of `Destination`, through a string.
    class function Convert(Source, Destination: TEncoding; const Bytes: TBytes): TBytes;
        overload;
    class function Convert(
      Source, Destination: TEncoding;
      const Bytes: TBytes;
      StartIndex, Count: Integer
    ): TBytes; overload;
    /// The length of the byte order mark at the start of `Buffer`, 0 without one. When `AEncoding`
    /// is `nil`, sets it to the encoding of the mark (UTF-8, or UTF-16 in either order), or to
    /// `Default` (UTF-8) without one; otherwise looks only for the mark of `AEncoding`.
    class function GetBufferEncoding(const Buffer: TBytes; var AEncoding: TEncoding): Integer;
        overload;
    /// The same, with `ADefaultEncoding` in place of `Default`.
    class function GetBufferEncoding(
      const Buffer: TBytes;
      var AEncoding: TEncoding;
      ADefaultEncoding: TEncoding
    ): Integer; overload;
    /// A new encoding, which the caller frees: 65001 (UTF-8), 1200 (UTF-16), 1201 (UTF-16
    /// big-endian), 20127 (ASCII) or 28591 (ISO-8859-1). Raises `ENotSupportedException` for any
    /// other code page.
    class function GetEncoding(CodePage: Integer): TEncoding;
    /// Whether `AEncoding` is one of the class properties, which must not be freed.
    class function IsStandardEncoding(AEncoding: TEncoding): Boolean;
    property CodePage: Cardinal read GetCodePage;
    /// The IANA name, such as `UTF-8`.
    property EncodingName: string read GetEncodingName;
    property IsSingleByte: Boolean read GetIsSingleByte;
    class property ASCII: TEncoding read GetASCII;
    /// ISO-8859-1: each byte is the character of the same number (Puy only).
    class property Latin1: TEncoding read GetLatin1;
    class property BigEndianUnicode: TEncoding read GetBigEndianUnicode;
    /// UTF-8 without a byte order mark, whatever the OS.
    class property Default: TEncoding read GetDefault;
    /// UTF-16, little-endian.
    class property Unicode: TEncoding read GetUnicode;
    /// UTF-8 with a byte order mark as its preamble. Replaces what is not valid by U+FFFD.
    class property UTF8: TEncoding read GetUTF8;
    /// UTF-8 that raises `EEncodingError` where `UTF8` puts U+FFFD (Puy only).
    class property UTF8Strict: TEncoding read GetUTF8Strict;
  end;

  /// The class of `UTF8`, `UTF8Strict` and `Default`.
  TUTF8Encoding = class(TEncoding)
  private
    FStrict: Boolean;
    FNoPreamble: Boolean;
    function Encode(const S: string): TBytes; override;
    function Decode(const Bytes: TBytes; Index, Count: Integer): string; override;
    function GetCodePage: Cardinal; override;
    function GetEncodingName: string; override;
  public
    function Clone: TEncoding; override;
    function GetPreamble: TBytes; override;
  end;

  /// UTF-16, little-endian: the class of `Unicode`.
  TUnicodeEncoding = class(TEncoding)
  private
    function Encode(const S: string): TBytes; override;
    function Decode(const Bytes: TBytes; Index, Count: Integer): string; override;
    function GetCodePage: Cardinal; override;
    function GetEncodingName: string; override;
  public
    function Clone: TEncoding; override;
    function GetPreamble: TBytes; override;
  end;

  /// UTF-16, big-endian: the class of `BigEndianUnicode`.
  TBigEndianUnicodeEncoding = class(TUnicodeEncoding)
  private
    function Encode(const S: string): TBytes; override;
    function Decode(const Bytes: TBytes; Index, Count: Integer): string; override;
    function GetCodePage: Cardinal; override;
    function GetEncodingName: string; override;
  public
    function Clone: TEncoding; override;
    function GetPreamble: TBytes; override;
  end;
