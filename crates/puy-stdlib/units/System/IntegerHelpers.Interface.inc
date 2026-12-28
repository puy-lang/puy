// ===== Integer type helpers (docs/spec/stdlib/System/Helpers.md) =====

type
  // The members of `Byte` besides the built-in ToString.
  TByteHelper = record helper for Byte
  public
    const
      MaxValue = High(Byte);
    const
      MinValue = Low(Byte);
    class function Parse(const S: string): Byte; static;
    class function Truncate(X: Byte): Byte; overload; static;
    class function Truncate(X: Word): Byte; overload; static;
    class function Truncate(X: Cardinal): Byte; overload; static;
    class function Truncate(X: UInt64): Byte; overload; static;
    class function Truncate(X: Int64): Byte; overload; static;
    class function TryParse(const S: string; out Value: Byte): Boolean; static;

    function ToBoolean: Boolean;
    function ToBytes: TArray<Byte>;
    function ToDouble: Double;
    function ToHexString: string; overload;
    function ToHexString(MinDigits: Integer): string; overload;
    function ToSingle: Single;
  end;

  // The members of `ShortInt` besides the built-in ToString.
  TShortIntHelper = record helper for ShortInt
  public
    const
      MaxValue = High(ShortInt);
    const
      MinValue = Low(ShortInt);
    class function Parse(const S: string): ShortInt; static;
    class function Truncate(X: Byte): ShortInt; overload; static;
    class function Truncate(X: Word): ShortInt; overload; static;
    class function Truncate(X: Cardinal): ShortInt; overload; static;
    class function Truncate(X: UInt64): ShortInt; overload; static;
    class function Truncate(X: Int64): ShortInt; overload; static;
    class function TryParse(const S: string; out Value: ShortInt): Boolean; static;

    function ShiftRightArithmetic(Count: Integer): ShortInt;
    function ToBoolean: Boolean;
    function ToBytes: TArray<Byte>;
    function ToDouble: Double;
    function ToHexString: string; overload;
    function ToHexString(MinDigits: Integer): string; overload;
    function ToSingle: Single;
  end;

  // The members of `Word` besides the built-in ToString.
  TWordHelper = record helper for Word
  public
    const
      MaxValue = High(Word);
    const
      MinValue = Low(Word);
    class function Parse(const S: string): Word; static;
    class function Truncate(X: Byte): Word; overload; static;
    class function Truncate(X: Word): Word; overload; static;
    class function Truncate(X: Cardinal): Word; overload; static;
    class function Truncate(X: UInt64): Word; overload; static;
    class function Truncate(X: Int64): Word; overload; static;
    class function TryParse(const S: string; out Value: Word): Boolean; static;

    function ToBoolean: Boolean;
    function ToBytes: TArray<Byte>;
    function ToDouble: Double;
    function ToHexString: string; overload;
    function ToHexString(MinDigits: Integer): string; overload;
    function ToSingle: Single;
  end;

  // The members of `SmallInt` besides the built-in ToString.
  TSmallIntHelper = record helper for SmallInt
  public
    const
      MaxValue = High(SmallInt);
    const
      MinValue = Low(SmallInt);
    class function Parse(const S: string): SmallInt; static;
    class function Truncate(X: Byte): SmallInt; overload; static;
    class function Truncate(X: Word): SmallInt; overload; static;
    class function Truncate(X: Cardinal): SmallInt; overload; static;
    class function Truncate(X: UInt64): SmallInt; overload; static;
    class function Truncate(X: Int64): SmallInt; overload; static;
    class function TryParse(const S: string; out Value: SmallInt): Boolean; static;

    function ShiftRightArithmetic(Count: Integer): SmallInt;
    function ToBoolean: Boolean;
    function ToBytes: TArray<Byte>;
    function ToDouble: Double;
    function ToHexString: string; overload;
    function ToHexString(MinDigits: Integer): string; overload;
    function ToSingle: Single;
  end;

  // The members of `Cardinal` besides the built-in ToString.
  TCardinalHelper = record helper for Cardinal
  public
    const
      MaxValue = High(Cardinal);
    const
      MinValue = Low(Cardinal);
    class function Parse(const S: string): Cardinal; static;
    class function Truncate(X: Byte): Cardinal; overload; static;
    class function Truncate(X: Word): Cardinal; overload; static;
    class function Truncate(X: Cardinal): Cardinal; overload; static;
    class function Truncate(X: UInt64): Cardinal; overload; static;
    class function Truncate(X: Int64): Cardinal; overload; static;
    class function TryParse(const S: string; out Value: Cardinal): Boolean; static;

    function ToBoolean: Boolean;
    function ToBytes: TArray<Byte>;
    function ToDouble: Double;
    function ToHexString: string; overload;
    function ToHexString(MinDigits: Integer): string; overload;
    function ToSingle: Single;
  end;

  // The members of `Integer` besides the built-in ToString.
  TIntegerHelper = record helper for Integer
  public
    const
      MaxValue = High(Integer);
    const
      MinValue = Low(Integer);
    class function Parse(const S: string): Integer; static;
    class function Truncate(X: Byte): Integer; overload; static;
    class function Truncate(X: Word): Integer; overload; static;
    class function Truncate(X: Cardinal): Integer; overload; static;
    class function Truncate(X: UInt64): Integer; overload; static;
    class function Truncate(X: Int64): Integer; overload; static;
    class function TryParse(const S: string; out Value: Integer): Boolean; static;

    function ShiftRightArithmetic(Count: Integer): Integer;
    function ToBoolean: Boolean;
    function ToBytes: TArray<Byte>;
    function ToDouble: Double;
    function ToHexString: string; overload;
    function ToHexString(MinDigits: Integer): string; overload;
    function ToSingle: Single;
  end;

  // The members of `UInt64` besides the built-in ToString.
  TUInt64Helper = record helper for UInt64
  public
    const
      MaxValue = High(UInt64);
    const
      MinValue = Low(UInt64);
    class function MultiplyHigh(A, B: UInt64): UInt64; static;
    class function Parse(const S: string): UInt64; static;
    class function Truncate(X: Byte): UInt64; overload; static;
    class function Truncate(X: Word): UInt64; overload; static;
    class function Truncate(X: Cardinal): UInt64; overload; static;
    class function Truncate(X: UInt64): UInt64; overload; static;
    class function Truncate(X: Int64): UInt64; overload; static;
    class function TryParse(const S: string; out Value: UInt64): Boolean; static;

    function ToBoolean: Boolean;
    function ToBytes: TArray<Byte>;
    function ToDouble: Double;
    function ToHexString: string; overload;
    function ToHexString(MinDigits: Integer): string; overload;
    function ToSingle: Single;
  end;

  // The members of `Int64` besides the built-in ToString.
  TInt64Helper = record helper for Int64
  public
    const
      MaxValue = High(Int64);
    const
      MinValue = Low(Int64);
    class function MultiplyHigh(A, B: Int64): Int64; static;
    class function Parse(const S: string): Int64; static;
    class function Truncate(X: Byte): Int64; overload; static;
    class function Truncate(X: Word): Int64; overload; static;
    class function Truncate(X: Cardinal): Int64; overload; static;
    class function Truncate(X: UInt64): Int64; overload; static;
    class function Truncate(X: Int64): Int64; overload; static;
    class function TryParse(const S: string; out Value: Int64): Boolean; static;

    function ShiftRightArithmetic(Count: Integer): Int64;
    function ToBoolean: Boolean;
    function ToBytes: TArray<Byte>;
    function ToDouble: Double;
    function ToHexString: string; overload;
    function ToHexString(MinDigits: Integer): string; overload;
    function ToSingle: Single;
  end;
