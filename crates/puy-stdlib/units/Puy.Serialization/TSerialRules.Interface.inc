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
    // Whether V equals Default(T) as KeyEquals compares them.
    class function IsDefault<T>(const V: T): Boolean; static;
  end;
