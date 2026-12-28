type
  TCommandLineArgKind = (cakFlag, cakCount, cakValue, cakList);

  // The values a number takes ([Range]). The integer bounds are those of an integer member; the
  // real ones are set for both, and the texts are those the help and the errors show
  TCommandLineRange = record
    HasMin: Boolean;
    HasMax: Boolean;
    IntMin: Int64;
    IntMax: Int64;
    RealMin: Double;
    RealMax: Double;
    MinText: string;
    MaxText: string;
  end;

  // One member of the type: an option or a positional argument (docs/spec/stdlib/
  // Puy.CommandLine/README.md 3, 4)
  TCommandLineArg = record
    // The key of the member in the code the compiler generates (Puy.Serialization 4.2)
    Key: string;
    // The long name (without --), the short name (#0 for none)
    Long: string;
    Short: Char;
    // Takes no name (true for the members of [AfterDoubleDash] too)
    Positional: Boolean;
    // [AfterDoubleDash]: a cakList takes the arguments after --, a cakFlag tells whether --
    // was given
    AfterDash: Boolean;
    Required: Boolean;
    Kind: TCommandLineArgKind;
    ValueName: string;
    Help: string;
    // The member as definition errors name it (TArgs.Port)
    Owner: string;
    // The declared name of the member
    Member: string;
    Range: TCommandLineRange;
  end;

  // The arguments of the top-level type or of one subcommand (a class of [SerialSubtypes]):
  // the members of the ancestors come first, so the top level's are the start of each
  // subcommand's
  TCommandLineShape = record
    // The name of the subcommand on the command line ('' for the top level)
    Name: string;
    // The type name the generated code compares ([SerialTypeName] or the class name)
    TypeName: string;
    Help: string;
    Args: TArray<TCommandLineArg>;
  end;

  // The arguments as parsed: the texts given for each member of the shape in use
  TCommandLineParse = class(TRefObject)
  public
    // The subcommand chosen (-1 for none), and the one the help was asked in
    Sub: Integer;
    HelpSub: Integer;
    Help: Boolean;
    Version: Boolean;
    // An unknown subcommand was given (its positional arguments are not reported)
    CommandError: Boolean;
    // By member: the texts given, and how many times the member was given
    Values: TArray<TArray<string>>;
    Counts: TArray<Integer>;
    // By member: an error was reported for it (its missing value is not reported again)
    Failed: TArray<Boolean>;
    Errors: TArray<TSerialError>;
    constructor Create(ArgCount: Integer);
    procedure Resize(ArgCount: Integer);
    procedure AddError(Kind: TSerialErrorKind; const Path, Message: string);
    procedure AddValue(Arg: Integer; const Text: string);
  end;

  TCommandLineReader = class;
  TCommandLineDefaults = class;

  // The arguments a type takes, read with RTTI, and the texts of the help and the errors
  TCommandLineDef = class(TRefObject)
  private
    function MakeShape(const T: TRttiType): TCommandLineShape;
    procedure AddMember(
      var S: TCommandLineShape;
      const Owner: TRttiType;
      const Name: string;
      const MemberType: TRttiType;
      const Member: TRttiObject;
      Naming: TSerialNaming
    );
    procedure CheckShape(const S: TCommandLineShape);
    procedure RequestHelp(const P: TCommandLineParse);
    procedure Take(
      const P: TCommandLineParse;
      const S: TCommandLineShape;
      K: Integer;
      HasValue: Boolean;
      const Value: string;
      const Args: TArray<string>;
      var I: Integer
    );
    function Usage(Sub: Integer): string;
  public
    ProgramName: string;
    Version: string;
    Top: TCommandLineShape;
    Subs: TArray<TCommandLineShape>;
    // The top-level class is abstract: a subcommand is required (seen when it is read)
    IsAbstract: Boolean;
    constructor Create(Info: PTypeInfo);
    function Shape(Sub: Integer): TCommandLineShape;
    function Empty(Sub: Integer): TCommandLineParse;
    function Parse(const Args: TArray<string>): TCommandLineParse;
    // Notes what reading told about the type (whether a subcommand is required)
    procedure Observe(const R: TCommandLineReader);
    function Errors(const P: TCommandLineParse; const R: TCommandLineReader): TArray<TSerialError>;
    function HelpText(Sub: Integer; const W: TCommandLineDefaults): string;
    function ErrorText(Sub: Integer; const Errors: TArray<TSerialError>): string;
  end;

  TCommandLineReaderState = (crsTop, crsObject, crsValue, crsArray, crsElement, crsDone);

  // Answers the code the compiler generates for SerialRead<T> from the parsed arguments: the
  // value is an object whose keys are the members given, in the order of the members; a
  // repeated member is an array of its texts
  TCommandLineReader = class(TSerialReader)
  private
    FParse: TCommandLineParse;
    FShape: TCommandLineShape;
    FState: TCommandLineReaderState;
    FArg: Integer;
    FNext: Integer;
    FElem: Integer;
    FPaths: TArray<string>;
    function Text(out S: string): Boolean;
    // The value read is that of [Count]: Read tells whether the count N is in the range
    function TakeCount(out N: Int64; out Read: Boolean): Boolean;
    function Bad(Kind: TSerialErrorKind; const At, Message: string): Boolean;
    // Records that S is outside the range of the member; False
    function Outside(const S: string): Boolean;
    function TryReadReal(const TypeName: string; out V: Double): Boolean;
  public
    constructor Create(const Def: TCommandLineDef; const P: TCommandLineParse);
    function Peek: TSerialKind; override;
    function BeginObject: Boolean; override;
    function NextName(out Name: string): Boolean; override;
    function BeginArray: Boolean; override;
    function NextElement: Boolean; override;
    function TryReadNull: Boolean; override;
    function ReadBoolean(out V: Boolean): Boolean; override;
    function ReadInt64(out V: Int64): Boolean; override;
    function ReadUInt64(out V: UInt64): Boolean; override;
    function ReadDouble(out V: Double): Boolean; override;
    function ReadSingle(out V: Single): Boolean; override;
    function ReadCurrency(out V: Currency): Boolean; override;
    function ReadString(out V: string): Boolean; override;
    function ReadBytes(out V: TBytes): Boolean; override;
    function ReadDateTime(out V: TDateTime): Boolean; override;
    function ReadInstant(out V: TInstant): Boolean; override;
    function ReadNumberText(out Text: string): Boolean; override;
    function PeekObjectKey(const Key: string; out Value: string): Boolean; override;
    procedure Skip; override;
    function Format: TSerialFormat; override;
    // The member an error's place is in (-1 for none)
    function ArgAt(const At: string): Integer;
    function ReadErrors: TArray<TSerialError>;
    property Shape: TCommandLineShape read FShape;
  end;

  // Keeps the text of each member a value writes that is not its type's default (the
  // [default: …] of the help)
  TCommandLineDefaults = class(TSerialWriter)
  private
    FKeys: TArray<string>;
    FTexts: TArray<string>;
    FDepth: Integer;
    FKey: string;
    FItems: string;
    FItemCount: Integer;
    procedure Add(const Key, S: string);
    procedure Value(const S: string);
  public
    constructor Create;
    procedure BeginObject(const TypeName: string); override;
    procedure WriteName(const Name: string); override;
    procedure EndObject; override;
    procedure BeginArray(Count: Int64); override;
    procedure EndArray; override;
    procedure WriteNull; override;
    procedure WriteBoolean(V: Boolean); override;
    procedure WriteInt64(V: Int64); override;
    procedure WriteUInt64(V: UInt64); override;
    procedure WriteDouble(V: Double); override;
    procedure WriteSingle(V: Single); override;
    procedure WriteCurrency(V: Currency); override;
    procedure WriteString(const V: string); override;
    procedure WriteBytes(const V: TBytes); override;
    procedure WriteDateTime(V: TDateTime); override;
    procedure WriteInstant(V: TInstant); override;
    procedure WriteEnum(const Name: string; Ordinal: Int64); override;
    function Format: TSerialFormat; override;
    function TextOf(const Key: string; out S: string): Boolean;
  end;

const
  // The width the help is wrapped to (docs/spec/stdlib/Puy.CommandLine/README.md 6)
  CommandLineWidth = 80;

procedure CommandLineFail(const Message: string);
begin
  raise ECommandLineDefinitionError.Create(Message);
end;

// The edit distance of A and B (insertions, deletions and substitutions of code units)
function CommandLineDistance(const A, B: string): Integer;
begin
  var Prev: TArray<Integer> := nil;
  var Cur: TArray<Integer> := nil;
  SetLength(Prev, Length(B) + 1);
  SetLength(Cur, Length(B) + 1);
  for var J := 0 to Length(B) do
    Prev[J] := J;
  for var I := 1 to Length(A) do
  begin
    Cur[0] := I;
    for var J := 1 to Length(B) do
    begin
      var Cost := 1;
      if A[I] = B[J] then
        Cost := 0;
      Cur[J] := Min(Min(Prev[J] + 1, Cur[J - 1] + 1), Prev[J - 1] + Cost);
    end;
    for var J := 0 to Length(B) do
      Prev[J] := Cur[J];
  end;
  Result := Prev[Length(B)];
end;

// ' (did you mean '<Prefix><name>'?)' for the nearest of Names to Name (at most 2 edits, and
// fewer than the length of Name; the first of the nearest), or ''
function CommandLineSuggest(
  const Name: string;
  const Names: TArray<string>;
  const Prefix: string
): string;
begin
  Result := '';
  var Best := 3;
  for var N in Names do
  begin
    var D := CommandLineDistance(Name, N);
    if (D < Best) and (D < Length(Name)) then
    begin
      Best := D;
      Result := ' (did you mean ''' + Prefix + N + '''?)';
    end;
  end;
end;

// Text wrapped to CommandLineWidth, its first line starting at column Indent and the others
// indented by Indent spaces; a line break in Text starts a new line
function CommandLineWrap(const Text: string; Indent: Integer): string;
begin
  Result := '';
  var Avail := CommandLineWidth - Indent;
  if Avail < 20 then
    Avail := 20;
  var First := True;
  var Line := '';
  var Word := '';
  for var I := 1 to Length(Text) + 1 do
  begin
    var C := #10;
    if I <= Length(Text) then
      C := Text[I];
    if (C = ' ') or (C = #10) then
    begin
      if Word <> '' then
      begin
        if Line = '' then
          Line := Word
        else if Length(Line) + 1 + Length(Word) <= Avail then
          Line := Line + ' ' + Word
        else
        begin
          if not First then
            Result := Result + #10 + StringOfChar(' ', Indent);
          Result := Result + Line;
          First := False;
          Line := Word;
        end;
        Word := '';
      end;
      if C = #10 then
      begin
        if not First then
          Result := Result + #10 + StringOfChar(' ', Indent);
        Result := Result + Line;
        First := False;
        Line := '';
      end;
    end
    else
      Word := Word + C;
  end;
end;

// Rows of the help: two spaces, the left column padded to the widest, two spaces and the
// description wrapped
function CommandLineRows(const Lefts, Descs: TArray<string>): string;
begin
  Result := '';
  var Width := 0;
  for var L in Lefts do
    if Length(L) > Width then
      Width := Length(L);
  for var I := 0 to High(Lefts) do
  begin
    Result := Result + '  ' + Lefts[I];
    if Descs[I] <> '' then
      Result := Result + StringOfChar(' ', Width - Length(Lefts[I]) + 2) +
          CommandLineWrap(Descs[I], Width + 4);
    Result := Result + #10;
  end;
end;

// The argument as the help and the errors show it: <NAME> / [NAME] (with ... when repeated)
// for a positional one, [-- <NAME>...] / -- <NAME>... for the one after --, --name <NAME>
// (--name for a flag, --name... when counted) for an option
function CommandLineDisplay(const A: TCommandLineArg): string;
begin
  if A.AfterDash then
  begin
    Result := '-- <' + A.ValueName + '>...';
    if not A.Required then
      Result := '[' + Result + ']';
  end
  else if A.Positional then
  begin
    if A.Required then
      Result := '<' + A.ValueName + '>'
    else
      Result := '[' + A.ValueName + ']';
    if A.Kind = TCommandLineArgKind.cakList then
      Result := Result + '...';
  end
  else
  begin
    Result := '--' + A.Long;
    case A.Kind of
      TCommandLineArgKind.cakValue, TCommandLineArgKind.cakList:
        Result := Result + ' <' + A.ValueName + '>';
      TCommandLineArgKind.cakCount:
        Result := Result + '...';
    end;
  end;
end;

// The argument as the errors name it: as the help shows it, but --name for a counted flag
function CommandLineNamed(const A: TCommandLineArg): string;
begin
  if A.Kind = TCommandLineArgKind.cakCount then
    Result := '--' + A.Long
  else
    Result := CommandLineDisplay(A);
end;

// The argument as the Path of an error names it: --name, or <NAME>
function CommandLinePath(const A: TCommandLineArg): string;
begin
  if A.Positional then
    Result := '<' + A.ValueName + '>'
  else
    Result := '--' + A.Long;
end;

// The error of a value given for A, or of the program's own check of it
function CommandLineInvalid(const A: TCommandLineArg; const Message: string): string;
begin
  Result := 'invalid value for ''' + CommandLineNamed(A) + ''': ' + Message;
end;

// The range as the help shows it ('' for none)
function CommandLineRangeShown(const R: TCommandLineRange): string;
begin
  if R.HasMin and R.HasMax then
    Result := '[range: ' + R.MinText + '..' + R.MaxText + ']'
  else if R.HasMin then
    Result := '[min: ' + R.MinText + ']'
  else if R.HasMax then
    Result := '[max: ' + R.MaxText + ']'
  else
    Result := '';
end;

// The range as the errors tell it
function CommandLineRangeRule(const R: TCommandLineRange): string;
begin
  if R.HasMin and R.HasMax then
    Result := 'must be from ' + R.MinText + ' to ' + R.MaxText
  else if R.HasMin then
    Result := 'must be at least ' + R.MinText
  else
    Result := 'must be at most ' + R.MaxText;
end;

function CommandLineHolds(const R: TCommandLineRange; V: Int64): Boolean;
begin
  Result := not (R.HasMin and (V < R.IntMin)) and not (R.HasMax and (V > R.IntMax));
end;

function CommandLineHoldsReal(const R: TCommandLineRange; V: Double): Boolean;
begin
  Result := not (R.HasMin and (V < R.RealMin)) and not (R.HasMax and (V > R.RealMax));
end;

procedure CommandLineRangeTypeFail(const Owner: string);
begin
  CommandLineFail('`[Range]` of `' + Owner + '` requires an integer or real type');
end;

// The range of [Range] on the member Owner, whose values are of type T
function CommandLineMakeRange(
  const RA: RangeAttribute;
  const Owner: string;
  const T: TRttiType
): TCommandLineRange;
begin
  Result := System.Default(TCommandLineRange);
  var IsInteger := T.TypeKind in [TTypeKind.tkInteger, TTypeKind.tkInt64];
  // The date types are floats to RTTI. A program's own type made from TDateTime looks like a
  // real type here, and ReadDateTime reports it
  var IsReal := (T.TypeKind = TTypeKind.tkFloat) and
      (T.QualifiedName <> 'System.TDateTime') and (T.QualifiedName <> 'System.TDate') and
      (T.QualifiedName <> 'System.TTime');
  if not (IsInteger or IsReal) then
    CommandLineRangeTypeFail(Owner);
  if RA.FIsReal then
  begin
    if IsInteger then
      CommandLineFail('`[Range]` of `' + Owner + '` requires integer bounds');
    if not (RA.FRealMin <= RA.FRealMax) then
      CommandLineFail('the `[Range]` of `' + Owner + '` is empty');
    Result.HasMin := RA.FRealMin <> NegInfinity;
    Result.HasMax := RA.FRealMax <> Infinity;
    Result.RealMin := RA.FRealMin;
    Result.RealMax := RA.FRealMax;
    Result.MinText := FloatToStr(RA.FRealMin);
    Result.MaxText := FloatToStr(RA.FRealMax);
  end
  else
  begin
    if RA.FIntMin > RA.FIntMax then
      CommandLineFail('the `[Range]` of `' + Owner + '` is empty');
    Result.HasMin := RA.FIntMin <> Low(Int64);
    Result.HasMax := RA.FIntMax <> High(Int64);
    Result.IntMin := RA.FIntMin;
    Result.IntMax := RA.FIntMax;
    Result.RealMin := RA.FIntMin;
    Result.RealMax := RA.FIntMax;
    Result.MinText := IntToStr(RA.FIntMin);
    Result.MaxText := IntToStr(RA.FIntMax);
  end;
end;

// Whether a value of the types the command line holds is written as one text
function CommandLineScalar(const T: TRttiType): Boolean;
begin
  case T.TypeKind of
    TTypeKind.tkInteger, TTypeKind.tkInt64, TTypeKind.tkEnumeration, TTypeKind.tkFloat, TTypeKind.tkUString, TTypeKind.tkLString, TTypeKind.tkWChar:
      Result := True;
    TTypeKind.tkRecord:
      Result := (T.QualifiedName = 'System.TInstant') or (T.QualifiedName = 'System.TTimeSpan');
  else
    Result := False;
  end;
end;

// Whether an argument after an option that takes a value is its value: not an option, but -
// alone and a negative number are values
function CommandLineIsValue(const S: string): Boolean;
begin
  Result := (Length(S) < 2) or (S[1] <> '-') or ((S[2] >= '0') and (S[2] <= '9')) or
      (S[2] = '.');
end;

constructor TCommandLineParse.Create(ArgCount: Integer);
begin
  inherited Create;
  Sub := -1;
  HelpSub := -1;
  Resize(ArgCount);
end;

procedure TCommandLineParse.Resize(ArgCount: Integer);
begin
  SetLength(Values, ArgCount);
  SetLength(Counts, ArgCount);
  SetLength(Failed, ArgCount);
end;

procedure TCommandLineParse.AddError(Kind: TSerialErrorKind; const Path, Message: string);
begin
  SetLength(Errors, Length(Errors) + 1);
  Errors[High(Errors)] := TSerialError.Create(Path, Kind, Message);
end;

procedure TCommandLineParse.AddValue(Arg: Integer; const Text: string);
begin
  SetLength(Values[Arg], Length(Values[Arg]) + 1);
  Values[Arg][High(Values[Arg])] := Text;
  Inc(Counts[Arg]);
end;

constructor TCommandLineDef.Create(Info: PTypeInfo);
var
  Ctx: TRttiContext;
begin
  inherited Create;
  Ctx := TRttiContext.Create;
  var T := Ctx.GetType(Info);
  if not (T.IsInstance or T.IsRecord) then
    CommandLineFail(
      '`' + T.Name +
          '` cannot be read from the command line: it is not a record or a class'
    );
  ProgramName := ChangeFileExt(ExtractFileName(ParamStr(0)), '');
  if ProgramName = '' then
    ProgramName := 'program';
  var VA := T.GetAttribute<VersionAttribute>;
  if VA <> nil then
    Version := VA.Version;
  Top := MakeShape(T);
  if not T.IsInstance then
    Exit;
  for var A in T.GetAttributes do
    if A is SerialSubtypesAttribute then
      for var C in SerialSubtypesAttribute(A).Types do
      begin
        var CT := Ctx.GetType(C);
        var S := MakeShape(CT);
        var TN := CT.GetAttribute<SerialTypeNameAttribute>;
        if TN <> nil then
        begin
          S.TypeName := TN.Name;
          S.Name := TN.Name;
        end
        else
        begin
          S.TypeName := CT.Name;
          var N := CT.Name;
          // The T of a type name (T followed by a capital letter)
          if (Length(N) > 1) and (N[1] = 'T') and (N[2] >= 'A') and (N[2] <= 'Z') then
            N := Copy(N, 2, MaxInt);
          if (Length(N) > 7) and (Copy(N, Length(N) - 6, 7) = 'Command') then
            N := Copy(N, 1, Length(N) - 7)
          else if (Length(N) > 3) and (Copy(N, Length(N) - 2, 3) = 'Cmd') then
            N := Copy(N, 1, Length(N) - 3);
          S.Name := TSerialRules.ConvertName(N, TSerialNaming.snKebabCase);
        end;
        for var Other in Subs do
          if Other.Name = S.Name then
            CommandLineFail(
              'two subcommands are named ''' + S.Name + ''': `' +
                  Other.TypeName + '` and `' + S.TypeName + '`'
            );
        SetLength(Subs, Length(Subs) + 1);
        Subs[High(Subs)] := S;
      end;
end;

function TCommandLineDef.MakeShape(const T: TRttiType): TCommandLineShape;
begin
  Result := System.Default(TCommandLineShape);
  var HA := T.GetAttribute<HelpAttribute>;
  if HA <> nil then
    Result.Help := HA.Text;
  // From the farthest ancestor: the members of each type are declared before its children's
  var Chain: TArray<TRttiType> := nil;
  var X := T;
  while X <> nil do
  begin
    SetLength(Chain, Length(Chain) + 1);
    Chain[High(Chain)] := X;
    X := X.BaseType;
  end;
  for var I := High(Chain) downto 0 do
  begin
    X := Chain[I];
    var Naming := TSerialNaming.snKebabCase;
    var NA := X.GetAttribute<SerialNamingAttribute>;
    if NA <> nil then
      Naming := NA.Naming;
    for var F in X.GetDeclaredFields do
      if F.Visibility >= TMemberVisibility.mvPublic then
        AddMember(Result, X, F.Name, F.FieldType, F, Naming);
    for var P in X.GetDeclaredProperties do
      if (P.Visibility >= TMemberVisibility.mvPublic) and P.IsReadable and P.IsWritable then
        AddMember(Result, X, P.Name, P.PropertyType, P, Naming);
  end;
  CheckShape(Result);
end;

procedure TCommandLineDef.AddMember(
  var S: TCommandLineShape;
  const Owner: TRttiType;
  const Name: string;
  const MemberType: TRttiType;
  const Member: TRttiObject;
  Naming: TSerialNaming
);
begin
  if Member.HasAttribute<SerialIgnoreAttribute> then
    Exit;
  var A := System.Default(TCommandLineArg);
  A.Owner := Owner.Name + '.' + Name;
  A.Member := Name;
  var SN := Member.GetAttribute<SerialNameAttribute>;
  if SN <> nil then
    A.Key := SN.Name
  else
    A.Key := TSerialRules.ConvertName(Name, Naming);
  A.Long := A.Key;
  var AN := Member.GetAttribute<ArgNameAttribute>;
  if AN <> nil then
  begin
    if AN.Name = '' then
      CommandLineFail('the `[ArgName]` of `' + A.Owner + '` is empty');
    A.Long := AN.Name;
  end;
  A.Positional := Member.HasAttribute<PositionalAttribute>;
  A.Required := Member.HasAttribute<RequiredAttribute>;
  var SA := Member.GetAttribute<ShortAttribute>;
  if SA <> nil then
    A.Short := SA.Name;
  var HA := Member.GetAttribute<HelpAttribute>;
  if HA <> nil then
    A.Help := HA.Text;
  var VN := Member.GetAttribute<ValueNameAttribute>;
  if VN <> nil then
    A.ValueName := VN.Name
  else
    A.ValueName := StringReplace(UpperCase(A.Long), '-', '_', [TReplaceFlag.rfReplaceAll]);
  // The kind of the argument by the type of the member
  var Elem: TRttiType := nil;
  var T := MemberType;
  if T.GenericDefinitionName = 'System.Nullable' then
    T := T.GetGenericArguments[0];
  if T.TypeKind = TTypeKind.tkDynArray then
    Elem := (T as TRttiDynamicArrayType).ElementType
  else if (T.GenericDefinitionName = 'System.Generics.Collections.TList') or
      (T.GenericDefinitionName = 'System.Generics.Collections.THashSet') then
    Elem := T.GetGenericArguments[0];
  if Member.HasAttribute<CountAttribute> then
  begin
    if not (MemberType.TypeKind in [TTypeKind.tkInteger, TTypeKind.tkInt64]) then
      CommandLineFail('`[Count]` of `' + A.Owner + '` requires an integer type');
    A.Kind := TCommandLineArgKind.cakCount;
  end
  else if (Elem <> nil) and (T = MemberType) and CommandLineScalar(Elem) and
      not ((Elem.TypeKind = TTypeKind.tkInteger) and (Elem.Name = 'Byte') and
      (T.TypeKind = TTypeKind.tkDynArray)) then
    A.Kind := TCommandLineArgKind.cakList
  else if (Elem = nil) and (MemberType.TypeKind = TTypeKind.tkEnumeration) and
      (MemberType.Name = 'Boolean') then
    A.Kind := TCommandLineArgKind.cakFlag
  else if (Elem = nil) and CommandLineScalar(T) then
    A.Kind := TCommandLineArgKind.cakValue
  else
    CommandLineFail(
      '`' + A.Owner + '` has type `' + MemberType.Name +
          '`, which cannot be a command line argument'
    );
  var RA := Member.GetAttribute<RangeAttribute>;
  if RA <> nil then
  begin
    // The type of one value: the element of repeated ones, the inside of a Nullable
    if Elem <> nil then
      T := Elem;
    A.Range := CommandLineMakeRange(RA, A.Owner, T);
  end;
  if Member.HasAttribute<AfterDoubleDashAttribute> then
  begin
    if not (A.Kind in [TCommandLineArgKind.cakList, TCommandLineArgKind.cakFlag]) then
      CommandLineFail(
        '`[AfterDoubleDash]` of `' + A.Owner +
            '` requires repeated values or `Boolean`'
      );
    if A.Positional then
      CommandLineFail(
        '`[Positional]` of `' + A.Owner +
            '` cannot be combined with `[AfterDoubleDash]`'
      );
    if A.Short <> #0 then
      CommandLineFail(
        '`[Short]` of `' + A.Owner +
            '` cannot be combined with `[AfterDoubleDash]`'
      );
    if A.Required and (A.Kind = TCommandLineArgKind.cakFlag) then
      CommandLineFail(
        '`[Required]` of `' + A.Owner +
            '` cannot be combined with `[AfterDoubleDash]` on a `Boolean`'
      );
    A.Positional := True;
    A.AfterDash := True;
  end;
  SetLength(S.Args, Length(S.Args) + 1);
  S.Args[High(S.Args)] := A;
end;

// The member of [AfterDoubleDash] of the kind (cakList or cakFlag); -1 for none
function CommandLineAfterDash(const S: TCommandLineShape; Kind: TCommandLineArgKind): Integer;
begin
  for var I := 0 to High(S.Args) do
    if S.Args[I].AfterDash and (S.Args[I].Kind = Kind) then
      Exit(I);
  Result := -1;
end;

procedure TCommandLineDef.CheckShape(const S: TCommandLineShape);
begin
  var ListAt := -1;
  for var I := 0 to High(S.Args) do
  begin
    var A := S.Args[I];
    if A.AfterDash then
    begin
      var First := CommandLineAfterDash(S, A.Kind);
      if First < I then
        CommandLineFail(
          '`[AfterDoubleDash]` is used by both `' + S.Args[First].Owner +
              '` and `' + A.Owner + '`'
        );
      Continue;
    end;
    if A.Positional then
    begin
      if A.Kind in [TCommandLineArgKind.cakFlag, TCommandLineArgKind.cakCount] then
        CommandLineFail('`' + A.Owner + '` takes no value and cannot be a positional argument');
      if A.Short <> #0 then
        CommandLineFail(
          '`[Short]` of `' + A.Owner +
              '` cannot be applied to a positional argument'
        );
      if ListAt >= 0 then
        CommandLineFail(
          '`' + S.Args[ListAt].Owner +
              '` takes repeated values but is not the last positional argument'
        );
      if A.Kind = TCommandLineArgKind.cakList then
        ListAt := I;
      Continue;
    end;
    if A.Short = 'h' then
      CommandLineFail('the short name ''-h'' of `' + A.Owner + '` is kept for --help');
    if A.Short = 'V' then
      CommandLineFail('the short name ''-V'' of `' + A.Owner + '` is kept for --version');
    if (A.Long = 'help') or (A.Long = 'version') then
      CommandLineFail(
        'the name ''--' + A.Long + ''' of `' + A.Owner + '` is kept for --' +
            A.Long
      );
    for var J := 0 to I - 1 do
    begin
      var B := S.Args[J];
      if B.Positional then
        Continue;
      if B.Long = A.Long then
        CommandLineFail(
          'the name ''--' + A.Long + ''' is used by both `' + B.Owner +
              '` and `' + A.Owner + '`'
        );
      if (A.Short <> #0) and (B.Short = A.Short) then
        CommandLineFail(
          'the short name ''-' + A.Short + ''' is used by both `' + B.Owner +
              '` and `' + A.Owner + '`'
        );
    end;
  end;
end;

function TCommandLineDef.Shape(Sub: Integer): TCommandLineShape;
begin
  if Sub < 0 then
    Result := Top
  else
    Result := Subs[Sub];
end;

function TCommandLineDef.Empty(Sub: Integer): TCommandLineParse;
begin
  Result := TCommandLineParse.Create(Length(Shape(Sub).Args));
  Result.Sub := Sub;
end;

procedure TCommandLineDef.RequestHelp(const P: TCommandLineParse);
begin
  if P.Help then
    Exit;
  P.Help := True;
  P.HelpSub := P.Sub;
end;

// The member K of S given (by the name Spelled), with Value when HasValue; the value of an
// option that takes one may be the next argument (Args[I])
procedure TCommandLineDef.Take(
  const P: TCommandLineParse;
  const S: TCommandLineShape;
  K: Integer;
  HasValue: Boolean;
  const Value: string;
  const Args: TArray<string>;
  var I: Integer
);
begin
  var A := S.Args[K];
  var Shown := CommandLineNamed(A);
  var At := CommandLinePath(A);
  case A.Kind of
    TCommandLineArgKind.cakCount:
      if HasValue then
      begin
        P.Failed[K] := True;
        P.AddError(
          TSerialErrorKind.sekInvalidValue,
          At,
          'option ''' + Shown +
              ''' does not take a value'
        );
      end
      else
        Inc(P.Counts[K]);
    TCommandLineArgKind.cakFlag, TCommandLineArgKind.cakValue, TCommandLineArgKind.cakList:
    begin
      var V := Value;
      if not HasValue then
      begin
        if A.Kind = TCommandLineArgKind.cakFlag then
          V := 'true'
        else if (I < Length(Args)) and CommandLineIsValue(Args[I]) then
        begin
          V := Args[I];
          Inc(I);
        end
        else
        begin
          P.Failed[K] := True;
          P.AddError(
            TSerialErrorKind.sekInvalidValue,
            At,
            'option ''' + Shown +
                ''' requires a value'
          );
          Exit;
        end;
      end;
      if (A.Kind <> TCommandLineArgKind.cakList) and (P.Counts[K] > 0) then
      begin
        if P.Counts[K] = 1 then
          P.AddError(
            TSerialErrorKind.sekInvalidValue,
            At,
            'option ''' + Shown +
                ''' was given more than once'
          );
        Inc(P.Counts[K]);
        Exit;
      end;
      P.AddValue(K, V);
    end;
  end;
end;

function TCommandLineDef.Parse(const Args: TArray<string>): TCommandLineParse;
begin
  var P := TCommandLineParse.Create(Length(Top.Args));
  Result := P;
  var S := Top;
  // The index of the next positional argument among those of S
  var Next := 0;
  var Rest := False;
  var I := 0;
  while I < Length(Args) do
  begin
    var A := Args[I];
    Inc(I);
    if not Rest and (A = '--') then
    begin
      Rest := True;
      Continue;
    end;
    if not Rest and (Length(A) > 2) and (A[1] = '-') and (A[2] = '-') then
    begin
      var Name := Copy(A, 3, MaxInt);
      var Value := '';
      var HasValue := False;
      var Eq := Pos('=', Name);
      if Eq > 0 then
      begin
        Value := Copy(Name, Eq + 1, MaxInt);
        Name := Copy(Name, 1, Eq - 1);
        HasValue := True;
      end;
      if Name = 'help' then
      begin
        RequestHelp(P);
        Continue;
      end;
      if (Name = 'version') and (Version <> '') then
      begin
        P.Version := True;
        Continue;
      end;
      var K := -1;
      var Names: TArray<string> := ['help'];
      if Version <> '' then
        Names := Names + ['version'];
      for var J := 0 to High(S.Args) do
        if not S.Args[J].Positional then
        begin
          if S.Args[J].Long = Name then
            K := J;
          Names := Names + [S.Args[J].Long];
        end;
      if K < 0 then
        P.AddError(
          TSerialErrorKind.sekUnknownKey,
          '--' + Name,
          'unknown option ''--' + Name +
              '''' + CommandLineSuggest(Name, Names, '--')
        )
      else
        Take(P, S, K, HasValue, Value, Args, I);
    end
    else if not Rest and (Length(A) > 1) and (A[1] = '-') then
    begin
      // Short names: flags written together, the last one may take the rest as its value
      var J := 2;
      while J <= Length(A) do
      begin
        var C := A[J];
        Inc(J);
        if C = 'h' then
        begin
          RequestHelp(P);
          Continue;
        end;
        if (C = 'V') and (Version <> '') then
        begin
          P.Version := True;
          Continue;
        end;
        var K := -1;
        for var L := 0 to High(S.Args) do
          if not S.Args[L].Positional and (S.Args[L].Short = C) then
            K := L;
        if K < 0 then
        begin
          P.AddError(TSerialErrorKind.sekUnknownKey, '-' + C, 'unknown option ''-' + C + '''');
          Break;
        end;
        if S.Args[K].Kind in [TCommandLineArgKind.cakFlag, TCommandLineArgKind.cakCount] then
          Take(P, S, K, False, '', Args, I)
        else
        begin
          var Tail := Copy(A, J, MaxInt);
          Take(P, S, K, Tail <> '', Tail, Args, I);
          Break;
        end;
      end;
    end
    else if (Length(Subs) > 0) and (P.Sub < 0) then
    begin
      if P.CommandError then
        Continue;
      var K := -1;
      var Names: TArray<string> := nil;
      for var J := 0 to High(Subs) do
      begin
        if Subs[J].Name = A then
          K := J;
        Names := Names + [Subs[J].Name];
      end;
      if K < 0 then
      begin
        P.CommandError := True;
        P.AddError(
          TSerialErrorKind.sekUnknownSubtype,
          '',
          'unknown command ''' + A + '''' +
              CommandLineSuggest(A, Names, '')
        );
        Continue;
      end;
      P.Sub := K;
      S := Subs[K];
      P.Resize(Length(S.Args));
    end
    else
    begin
      var K := -1;
      if Rest then
        K := CommandLineAfterDash(S, TCommandLineArgKind.cakList);
      if K >= 0 then
      begin
        P.AddValue(K, A);
        Continue;
      end;
      var N := 0;
      for var J := 0 to High(S.Args) do
        if S.Args[J].Positional and not S.Args[J].AfterDash then
        begin
          if N = Next then
          begin
            K := J;
            Break;
          end;
          Inc(N);
        end;
      if K < 0 then
        P.AddError(TSerialErrorKind.sekUnknownKey, '', 'unexpected argument ''' + A + '''')
      else
      begin
        P.AddValue(K, A);
        if S.Args[K].Kind <> TCommandLineArgKind.cakList then
          Inc(Next);
      end;
    end;
  end;
  // Told to the shape in use at the end: `--` may come before the subcommand. False is told
  // too, whatever value the member had
  var Given := CommandLineAfterDash(S, TCommandLineArgKind.cakFlag);
  if Given >= 0 then
  begin
    if Rest then
      P.AddValue(Given, 'true')
    else
      P.AddValue(Given, 'false');
  end;
end;

procedure TCommandLineDef.Observe(const R: TCommandLineReader);
begin
  for var E in R.ReadErrors do
    if (E.Kind = TSerialErrorKind.sekUnknownSubtype) and (E.Path = '') then
      IsAbstract := True;
end;

function TCommandLineDef.Errors(
  const P: TCommandLineParse;
  const R: TCommandLineReader
): TArray<TSerialError>;
begin
  Result := Copy(P.Errors);
  for var E in R.ReadErrors do
  begin
    var Err := E;
    if E.Kind = TSerialErrorKind.sekUnknownSubtype then
    begin
      if P.CommandError then
        Continue;
      Err := TSerialError.Create('', E.Kind, 'a subcommand is required');
    end
    else
    begin
      var K := R.ArgAt(E.Path);
      if K >= 0 then
      begin
        var A := R.Shape.Args[K];
        if (E.Kind = TSerialErrorKind.sekMissingRequired) and P.Failed[K] then
          Continue;
        if E.Kind = TSerialErrorKind.sekMissingRequired then
          Err := TSerialError.Create(
            CommandLinePath(A),
            E.Kind,
            'the argument ''' +
                CommandLineNamed(A) + ''' is required'
          )
        else
          Err := TSerialError.Create(
            CommandLinePath(A),
            E.Kind,
            CommandLineInvalid(A, E.Message)
          );
      end;
    end;
    SetLength(Result, Length(Result) + 1);
    Result[High(Result)] := Err;
  end;
end;

function TCommandLineDef.Usage(Sub: Integer): string;
begin
  var S := Shape(Sub);
  Result := 'Usage: ' + ProgramName;
  if Sub >= 0 then
    Result := Result + ' ' + S.Name;
  Result := Result + ' [OPTIONS]';
  for var A in S.Args do
    if not A.Positional and A.Required then
      Result := Result + ' ' + CommandLineDisplay(A);
  if (Sub < 0) and (Length(Subs) > 0) then
  begin
    if IsAbstract then
      Result := Result + ' <COMMAND>'
    else
      Result := Result + ' [COMMAND]';
  end
  else
  begin
    for var A in S.Args do
      if A.Positional and not A.AfterDash then
        Result := Result + ' ' + CommandLineDisplay(A);
    var K := CommandLineAfterDash(S, TCommandLineArgKind.cakList);
    if K >= 0 then
      Result := Result + ' ' + CommandLineDisplay(S.Args[K]);
  end;
end;

function TCommandLineDef.HelpText(Sub: Integer; const W: TCommandLineDefaults): string;
begin
  var S := Shape(Sub);
  Result := '';
  if S.Help <> '' then
    Result := CommandLineWrap(S.Help, 0) + #10#10;
  Result := Result + Usage(Sub) + #10;
  var Lefts: TArray<string> := nil;
  var Descs: TArray<string> := nil;
  var Commands := (Sub < 0) and (Length(Subs) > 0);
  if Commands then
  begin
    for var C in Subs do
    begin
      Lefts := Lefts + [C.Name];
      Descs := Descs + [C.Help];
    end;
    Result := Result + #10'Commands:'#10 + CommandLineRows(Lefts, Descs);
  end;
  Lefts := nil;
  Descs := nil;
  var Opts: TArray<string> := nil;
  var OptDescs: TArray<string> := nil;
  // The row of the arguments after --, the last of Arguments: as in the usage
  var AfterLeft: TArray<string> := nil;
  var AfterDesc: TArray<string> := nil;
  for var A in S.Args do
  begin
    // Whether -- was given is not an argument of its own
    if A.AfterDash and (A.Kind = TCommandLineArgKind.cakFlag) then
      Continue;
    var D := A.Help;
    var Bounds := CommandLineRangeShown(A.Range);
    if Bounds <> '' then
    begin
      if D <> '' then
        D := D + ' ';
      D := D + Bounds;
    end;
    var V: string;
    if W.TextOf(A.Key, V) then
    begin
      if D <> '' then
        D := D + ' ';
      D := D + '[default: ' + V + ']';
    end;
    if A.Positional then
    begin
      if Commands then
        Continue;
      if A.AfterDash then
      begin
        AfterLeft := [CommandLineDisplay(A)];
        AfterDesc := [D];
        Continue;
      end;
      Lefts := Lefts + [CommandLineDisplay(A)];
      Descs := Descs + [D];
    end
    else
    begin
      var L := '    ';
      if A.Short <> #0 then
        L := '-' + A.Short + ', ';
      Opts := Opts + [L + CommandLineDisplay(A)];
      OptDescs := OptDescs + [D];
    end;
  end;
  Lefts := Lefts + AfterLeft;
  Descs := Descs + AfterDesc;
  if Length(Lefts) > 0 then
    Result := Result + #10'Arguments:'#10 + CommandLineRows(Lefts, Descs);
  Opts := Opts + ['-h, --help'];
  OptDescs := OptDescs + ['Print help.'];
  if (Version <> '') and (Sub < 0) then
  begin
    Opts := Opts + ['-V, --version'];
    OptDescs := OptDescs + ['Print version.'];
  end;
  Result := Result + #10'Options:'#10 + CommandLineRows(Opts, OptDescs);
end;

function TCommandLineDef.ErrorText(Sub: Integer; const Errors: TArray<TSerialError>): string;
begin
  Result := '';
  for var E in Errors do
    Result := Result + 'error: ' + E.Message + #10;
  var Name := ProgramName;
  if Sub >= 0 then
    Name := Name + ' ' + Subs[Sub].Name;
  Result := Result + #10 + Usage(Sub) + #10'Try ''' + Name +
      ' --help'' for more information.'#10;
end;

// Whether the class C is one of the subcommands T lists; its place among them in Sub
function CommandLineSubOf(const T, C: TRttiType; out Sub: Integer): Boolean;
begin
  Sub := -1;
  var Ctx := TRttiContext.Create;
  for var A in T.GetAttributes do
    if A is SerialSubtypesAttribute then
      for var S in SerialSubtypesAttribute(A).Types do
      begin
        Inc(Sub);
        if Ctx.GetType(S).Handle = C.Handle then
          Exit(True);
      end;
  Sub := -1;
  Result := False;
end;

// The result of an error the program found in arguments read as T (a subcommand's class shows
// the subcommand): about the argument of the member Member when HasMember
function CommandLineOwnError(
  const T: TRttiType;
  HasMember: Boolean;
  const Member, Message: string
): TCommandLineResult;
begin
  var Top := T;
  var Sub := -1;
  var X := T;
  while X <> nil do
  begin
    if CommandLineSubOf(X, T, Sub) then
    begin
      Top := X;
      Break;
    end;
    X := X.BaseType;
  end;
  var Def := TCommandLineDef.Create(Top.Handle);
  var Err := TSerialError.Create('', TSerialErrorKind.sekInvalidValue, Message);
  if HasMember then
  begin
    var Args := Def.Shape(Sub).Args;
    var K := High(Args);
    while (K >= 0) and
        not (SameText(Args[K].Member, Member) and
        not (Args[K].AfterDash and (Args[K].Kind = TCommandLineArgKind.cakFlag))) do
      Dec(K);
    if K < 0 then
      CommandLineFail('`' + T.Name + '` has no argument named `' + Member + '`');
    Err.Path := CommandLinePath(Args[K]);
    Err.Message := CommandLineInvalid(Args[K], Message);
  end;
  Result := System.Default(TCommandLineResult);
  Result.Outcome := TCommandLineOutcome.coError;
  Result.ExitCode := 2;
  Result.Errors := [Err];
  Result.Text := Def.ErrorText(Sub, Result.Errors);
end;

constructor TCommandLineReader.Create(const Def: TCommandLineDef; const P: TCommandLineParse);
begin
  var Options := TSerialOptions.Default;
  Options.Naming := TSerialNaming.snKebabCase;
  Options.UnknownKeys := TSerialUnknownKeys.ukError;
  Options.CaseInsensitiveKeys := True;
  inherited Create(Options);
  FParse := P;
  FShape := Def.Shape(P.Sub);
  FState := TCommandLineReaderState.crsTop;
end;

function TCommandLineReader.Bad(Kind: TSerialErrorKind; const At, Message: string): Boolean;
begin
  AddError(Kind, At, Message);
  Result := False;
end;

function TCommandLineReader.Outside(const S: string): Boolean;
begin
  Result := Bad(
    TSerialErrorKind.sekOutOfRange,
    Path,
    CommandLineRangeRule(FShape.Args[FArg].Range) + ' but found ' + ShownValue(S)
  );
end;

// The text of the value read (moving past it); False when no text is to be read
function TCommandLineReader.Text(out S: string): Boolean;
begin
  S := '';
  Result := True;
  case FState of
    TCommandLineReaderState.crsValue:
    begin
      if Length(FParse.Values[FArg]) > 0 then
        S := FParse.Values[FArg][0];
      FState := TCommandLineReaderState.crsObject;
    end;
    TCommandLineReaderState.crsElement:
    begin
      S := FParse.Values[FArg][FElem];
      FState := TCommandLineReaderState.crsArray;
    end;
  else
    Result := False;
  end;
end;

function TCommandLineReader.TakeCount(out N: Int64; out Read: Boolean): Boolean;
begin
  N := 0;
  Read := False;
  Result := (FState = TCommandLineReaderState.crsValue) and
      (FShape.Args[FArg].Kind = TCommandLineArgKind.cakCount);
  if not Result then
    Exit;
  N := FParse.Counts[FArg];
  FState := TCommandLineReaderState.crsObject;
  Read := CommandLineHolds(FShape.Args[FArg].Range, N) or Outside(IntToStr(N));
end;

function TCommandLineReader.Peek: TSerialKind;
begin
  case FState of
    TCommandLineReaderState.crsTop:
      Result := TSerialKind.skObject;
    TCommandLineReaderState.crsValue:
      case FShape.Args[FArg].Kind of
        TCommandLineArgKind.cakFlag:
          Result := TSerialKind.skBoolean;
        TCommandLineArgKind.cakCount:
          Result := TSerialKind.skNumber;
        TCommandLineArgKind.cakList:
          Result := TSerialKind.skArray;
      else
        Result := TSerialKind.skString;
      end;
  else
    Result := TSerialKind.skString;
  end;
end;

function TCommandLineReader.BeginObject: Boolean;
begin
  if FState <> TCommandLineReaderState.crsTop then
  begin
    Result := Bad(TSerialErrorKind.sekTypeMismatch, Path, 'expected an object');
    Skip;
    Exit;
  end;
  Entered(True);
  SetLength(FPaths, Length(FShape.Args));
  for var I := 0 to High(FShape.Args) do
    FPaths[I] := ChildPath(FShape.Args[I].Key);
  FState := TCommandLineReaderState.crsObject;
  FNext := 0;
  Result := True;
end;

function TCommandLineReader.NextName(out Name: string): Boolean;
begin
  Name := '';
  if FState <> TCommandLineReaderState.crsObject then
    Exit(False);
  while FNext < Length(FShape.Args) do
  begin
    var I := FNext;
    Inc(FNext);
    if FParse.Counts[I] > 0 then
    begin
      Name := FShape.Args[I].Key;
      Named(Name);
      FArg := I;
      FState := TCommandLineReaderState.crsValue;
      Exit(True);
    end;
  end;
  Left;
  FState := TCommandLineReaderState.crsDone;
  Result := False;
end;

function TCommandLineReader.BeginArray: Boolean;
begin
  if (FState <> TCommandLineReaderState.crsValue) or
      (FShape.Args[FArg].Kind <> TCommandLineArgKind.cakList) then
  begin
    Result := Bad(TSerialErrorKind.sekTypeMismatch, Path, 'expected repeated values');
    Skip;
    Exit;
  end;
  Entered(False);
  FElem := -1;
  FState := TCommandLineReaderState.crsArray;
  Result := True;
end;

function TCommandLineReader.NextElement: Boolean;
begin
  if FState <> TCommandLineReaderState.crsArray then
    Exit(False);
  Inc(FElem);
  if FElem < Length(FParse.Values[FArg]) then
  begin
    NextIndex;
    FState := TCommandLineReaderState.crsElement;
    Exit(True);
  end;
  Left;
  FState := TCommandLineReaderState.crsObject;
  Result := False;
end;

function TCommandLineReader.TryReadNull: Boolean;
begin
  Result := False;
end;

function TCommandLineReader.ReadBoolean(out V: Boolean): Boolean;
begin
  V := False;
  var S: string;
  if not Text(S) then
    Exit(False);
  if SameText(S, 'true') then
    V := True
  else if not SameText(S, 'false') then
    Exit(
      Bad(
        TSerialErrorKind.sekTypeMismatch,
        Path,
        'expected true or false but found ''' +
            ShownValue(S) + ''''
      )
    );
  Result := True;
end;

function TCommandLineReader.ReadInt64(out V: Int64): Boolean;
begin
  V := 0;
  var Read: Boolean;
  if TakeCount(V, Read) then
    Exit(Read);
  var S: string;
  if not Text(S) then
    Exit(False);
  var Negative: Boolean;
  var Magnitude: UInt64;
  if not TryParseInteger(S, Negative, Magnitude) then
    Exit(
      Bad(
        TSerialErrorKind.sekTypeMismatch,
        Path,
        'expected an integer but found ''' +
            ShownValue(S) + ''''
      )
    );
  if Negative then
  begin
    if Magnitude > UInt64(9223372036854775808) then
      Exit(
        Bad(
          TSerialErrorKind.sekOutOfRange,
          Path,
          ShownValue(S) +
              ' is out of range for `Int64`'
        )
      );
    // 2^63 is the only magnitude that does not fit Int64 (Low(Int64))
    if Magnitude = UInt64(9223372036854775808) then
      V := Low(Int64)
    else
      V := -Int64(Magnitude);
  end
  else if Magnitude > UInt64(High(Int64)) then
    Exit(
      Bad(
        TSerialErrorKind.sekOutOfRange,
        Path,
        ShownValue(S) +
            ' is out of range for `Int64`'
      )
    )
  else
    V := Int64(Magnitude);
  if not CommandLineHolds(FShape.Args[FArg].Range, V) then
    Exit(Outside(S));
  Result := True;
end;

function TCommandLineReader.ReadUInt64(out V: UInt64): Boolean;
begin
  V := 0;
  var N: Int64;
  var Read: Boolean;
  if TakeCount(N, Read) then
  begin
    V := UInt64(N);
    Exit(Read);
  end;
  var S: string;
  if not Text(S) then
    Exit(False);
  var Negative: Boolean;
  var Magnitude: UInt64;
  if not TryParseInteger(S, Negative, Magnitude) then
    Exit(
      Bad(
        TSerialErrorKind.sekTypeMismatch,
        Path,
        'expected an integer but found ''' +
            ShownValue(S) + ''''
      )
    );
  if Negative and (Magnitude <> 0) then
    Exit(
      Bad(
        TSerialErrorKind.sekOutOfRange,
        Path,
        ShownValue(S) +
            ' is out of range for `UInt64`'
      )
    );
  V := Magnitude;
  var R := FShape.Args[FArg].Range;
  // A value above High(Int64) is above every bound
  var Holds := not R.HasMax;
  if V <= UInt64(High(Int64)) then
    Holds := CommandLineHolds(R, Int64(V));
  if not Holds then
    Exit(Outside(S));
  Result := True;
end;

function TCommandLineReader.TryReadReal(const TypeName: string; out V: Double): Boolean;
begin
  V := 0;
  var S: string;
  if not Text(S) then
    Exit(False);
  if not IsNumberText(S) then
    Exit(
      Bad(
        TSerialErrorKind.sekTypeMismatch,
        Path,
        'expected a number but found ''' +
            ShownValue(S) + ''''
      )
    );
  V := StrToFloat(S);
  if IsInfinite(V) then
  begin
    V := 0;
    Exit(
      Bad(
        TSerialErrorKind.sekOutOfRange,
        Path,
        ShownValue(S) +
            ' is out of range for `' + TypeName + '`'
      )
    );
  end;
  // Before the value is rounded to Single: 0.7 is not below a bound of 0.7
  if not CommandLineHoldsReal(FShape.Args[FArg].Range, V) then
    Exit(Outside(S));
  Result := True;
end;

function TCommandLineReader.ReadDouble(out V: Double): Boolean;
begin
  Result := TryReadReal('Double', V);
end;

function TCommandLineReader.ReadSingle(out V: Single): Boolean;
begin
  V := 0;
  var Text := '';
  if FState = TCommandLineReaderState.crsValue then
    Text := FParse.Values[FArg][0]
  else if FState = TCommandLineReaderState.crsElement then
    Text := FParse.Values[FArg][FElem];
  var D: Double;
  if not TryReadReal('Single', D) then
    Exit(False);
  var S: Single := D;
  if IsInfinite(S) then
    Exit(
      Bad(
        TSerialErrorKind.sekOutOfRange,
        Path,
        ShownValue(Text) +
            ' is out of range for `Single`'
      )
    );
  V := S;
  Result := True;
end;

function TCommandLineReader.ReadCurrency(out V: Currency): Boolean;
begin
  V := 0;
  var S: string;
  if not Text(S) then
    Exit(False);
  if not IsNumberText(S) then
    Exit(
      Bad(
        TSerialErrorKind.sekTypeMismatch,
        Path,
        'expected a number but found ''' +
            ShownValue(S) + ''''
      )
    );
  if not TryParseCurrency(S, V) then
    Exit(
      Bad(
        TSerialErrorKind.sekOutOfRange,
        Path,
        ShownValue(S) +
            ' cannot be represented as `Currency`'
      )
    );
  if not CommandLineHoldsReal(FShape.Args[FArg].Range, StrToFloat(S)) then
    Exit(Outside(S));
  Result := True;
end;

function TCommandLineReader.ReadString(out V: string): Boolean;
begin
  Result := Text(V);
end;

function TCommandLineReader.ReadBytes(out V: TBytes): Boolean;
begin
  V := nil;
  // Not reached: a member of TBytes is a definition error
  Skip;
  Result := Bad(TSerialErrorKind.sekTypeMismatch, Path, 'bytes cannot be given');
end;

function TCommandLineReader.ReadDateTime(out V: TDateTime): Boolean;
begin
  V := 0;
  var S: string;
  if not Text(S) then
    Exit(False);
  var R := FShape.Args[FArg].Range;
  if R.HasMin or R.HasMax then
    CommandLineRangeTypeFail(FShape.Args[FArg].Owner);
  if not TSerialRules.TryStringToDateTime(S, V) then
  begin
    V := 0;
    Exit(
      Bad(
        TSerialErrorKind.sekInvalidValue,
        Path,
        '''' + ShownValue(S) +
            ''' is not a valid date and time'
      )
    );
  end;
  Result := True;
end;

function TCommandLineReader.ReadInstant(out V: TInstant): Boolean;
begin
  V := System.Default(TInstant);
  var S: string;
  if not Text(S) then
    Exit(False);
  if not TInstant.TryParse(S, V) then
  begin
    V := System.Default(TInstant);
    Exit(
      Bad(
        TSerialErrorKind.sekInvalidValue,
        Path,
        '''' + ShownValue(S) +
            ''' is not a valid RFC 3339 date and time'
      )
    );
  end;
  Result := True;
end;

function TCommandLineReader.ReadNumberText(out Text: string): Boolean;
begin
  if not Self.Text(Text) then
    Exit(False);
  if not IsNumberText(Text) then
  begin
    Result := Bad(
      TSerialErrorKind.sekTypeMismatch,
      Path,
      'expected a number but found ''' +
          ShownValue(Text) + ''''
    );
    Text := '';
    Exit;
  end;
  Result := True;
end;

function TCommandLineReader.PeekObjectKey(const Key: string; out Value: string): Boolean;
begin
  Value := '';
  Result := (FState = TCommandLineReaderState.crsTop) and (FParse.Sub >= 0);
  if Result then
    Value := FShape.TypeName;
end;

procedure TCommandLineReader.Skip;
begin
  case FState of
    TCommandLineReaderState.crsTop:
      FState := TCommandLineReaderState.crsDone;
    TCommandLineReaderState.crsObject:
    begin
      Left;
      FState := TCommandLineReaderState.crsDone;
    end;
    TCommandLineReaderState.crsValue:
      FState := TCommandLineReaderState.crsObject;
    TCommandLineReaderState.crsArray:
    begin
      Left;
      FState := TCommandLineReaderState.crsObject;
    end;
    TCommandLineReaderState.crsElement:
      FState := TCommandLineReaderState.crsArray;
  end;
end;

function TCommandLineReader.Format: TSerialFormat;
begin
  Result := TSerialFormat.sfCommandLine;
end;

function TCommandLineReader.ArgAt(const At: string): Integer;
begin
  for var I := 0 to High(FPaths) do
    if (At = FPaths[I]) or (Copy(At, 1, Length(FPaths[I]) + 1) = FPaths[I] + '/') then
      Exit(I);
  Result := -1;
end;

function TCommandLineReader.ReadErrors: TArray<TSerialError>;
begin
  Result := Errors;
end;

constructor TCommandLineDefaults.Create;
begin
  var Options := TSerialOptions.Default;
  Options.Naming := TSerialNaming.snKebabCase;
  Options.OmitDefaults := True;
  inherited Create(Options);
end;

procedure TCommandLineDefaults.Add(const Key, S: string);
begin
  FKeys := FKeys + [Key];
  FTexts := FTexts + [S];
end;

procedure TCommandLineDefaults.Value(const S: string);
begin
  if FDepth = 1 then
    Add(FKey, S)
  else if FDepth = 2 then
  begin
    if FItemCount > 0 then
      FItems := FItems + ', ';
    FItems := FItems + S;
    Inc(FItemCount);
  end;
end;

procedure TCommandLineDefaults.BeginObject(const TypeName: string);
begin
  Inc(FDepth);
end;

procedure TCommandLineDefaults.WriteName(const Name: string);
begin
  if FDepth = 1 then
    FKey := Name;
end;

procedure TCommandLineDefaults.EndObject;
begin
  Dec(FDepth);
end;

procedure TCommandLineDefaults.BeginArray(Count: Int64);
begin
  Inc(FDepth);
  if FDepth = 2 then
  begin
    FItems := '';
    FItemCount := 0;
  end;
end;

procedure TCommandLineDefaults.EndArray;
begin
  if FDepth = 2 then
    Add(FKey, FItems);
  Dec(FDepth);
end;

procedure TCommandLineDefaults.WriteNull;
begin
end;

procedure TCommandLineDefaults.WriteBoolean(V: Boolean);
begin
  if V then
    Value('true')
  else
    Value('false');
end;

procedure TCommandLineDefaults.WriteInt64(V: Int64);
begin
  Value(IntToStr(V));
end;

procedure TCommandLineDefaults.WriteUInt64(V: UInt64);
begin
  Value(IntToStr(V));
end;

procedure TCommandLineDefaults.WriteDouble(V: Double);
begin
  Value(FloatToStr(V));
end;

procedure TCommandLineDefaults.WriteSingle(V: Single);
begin
  Value(FloatToStr(V));
end;

procedure TCommandLineDefaults.WriteCurrency(V: Currency);
begin
  Value(TValue.From<Currency>(V).ToString);
end;

procedure TCommandLineDefaults.WriteString(const V: string);
begin
  Value(V);
end;

procedure TCommandLineDefaults.WriteBytes(const V: TBytes);
begin
end;

procedure TCommandLineDefaults.WriteDateTime(V: TDateTime);
begin
  Value(TSerialRules.DateTimeToString(V));
end;

procedure TCommandLineDefaults.WriteInstant(V: TInstant);
begin
  Value(V.ToString);
end;

procedure TCommandLineDefaults.WriteEnum(const Name: string; Ordinal: Int64);
begin
  Value(Name);
end;

function TCommandLineDefaults.Format: TSerialFormat;
begin
  Result := TSerialFormat.sfCommandLine;
end;

function TCommandLineDefaults.TextOf(const Key: string; out S: string): Boolean;
begin
  S := '';
  for var I := 0 to High(FKeys) do
    if FKeys[I] = Key then
    begin
      S := FTexts[I];
      Exit(True);
    end;
  Result := False;
end;
