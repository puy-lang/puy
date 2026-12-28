type
  // The rules of the conversion kept in one place: the code the compiler generates calls the
  // string forms, the path through RTTI calls all of them (the compiler applies ConvertName at
  // compile time with the same rule written in Rust).
  TSerialRules = class sealed
  public
    // The name in the naming Naming: the words of Name, in lowercase ASCII, joined as Naming
    // says (snAsDeclared keeps Name).
    class function ConvertName(const Name: string; Naming: TSerialNaming): string; static;
    // YYYY-MM-DDThh:mm:ss, with .fff when the milliseconds are not 0; ESerializationError
    // (sekOutOfRange) outside the years 1 to 9999.
    class function DateTimeToString(V: TDateTime): string; static;
    class function TryStringToDateTime(const S: string; out V: TDateTime): Boolean; static;
    // An ISO 8601 duration of days, hours, minutes and seconds (PT0S for 0).
    class function TimeSpanToString(const V: TTimeSpan): string; static;
    class function TryStringToTimeSpan(const S: string; out V: TTimeSpan): Boolean; static;
    // 8-4-4-4-12 hexadecimal digits in lowercase, without braces; read with or without braces,
    // in either case.
    class function GuidToString(const V: TGUID): string; static;
    class function TryStringToGuid(const S: string; out V: TGUID): Boolean; static;
    // The exact Currency value of a decimal number: an optional '-', one or more digits, and
    // optionally '.' with one to four digits. False and zero for any other form (an exponent,
    // '+', spaces) and outside the range of Currency. Without AllowLeadingZeros the integer part
    // takes no zero before other digits (the form of a JSON number: '0.5' but not '007.5').
    // TryStrToCurr of System.SysUtils, with ccLeadingZeros when AllowLeadingZeros.
    class function TryDecimalToCurrency(
      const S: string;
      AllowLeadingZeros: Boolean;
      out V: Currency
    ): Boolean; static;
    // The Currency value of D when converting it gives back D. InRange is False for values
    // outside the range of Currency and for nonfinite values; True with False as the result
    // for numbers that cannot be represented with four decimal places. False sets V to zero.
    class function TryFloatToCurrency(D: Double; out V: Currency; out InRange: Boolean): Boolean;
        static;
    // The Double whose shortest decimal text is that of V; V itself when it is not finite.
    class function SingleToDouble(V: Single): Double; static;
    // The Double of V; False when converting it back does not give V.
    class function TryCurrencyToFloat(V: Currency; out D: Double): Boolean; static;
    // Whether the message of a parse error reports the nesting depth limit.
    class function IsDepthMessage(const Message: string): Boolean; static;
    // Whether V equals Default(T) as KeyEquals compares them.
    class function IsDefault<T>(const V: T): Boolean; static;
    // The type an ordinal type is made from, followed to its end: a subrange's base type, a
    // distinct type's original (at most 16 steps). The type itself when it has none and when it
    // is not an ordinal type (a set type included). The attributes of an enumerated type are
    // read from this type.
    class function OrdinalRoot(P: PTypeInfo): PTypeInfo; static;
  end;
