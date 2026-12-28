// Reads the text of a template into its nodes (docs/spec/stdlib/Puy.Templates/README.md chapters
// 2 and 3). Everything that does not depend on the values is checked here.

const
  // How deep tags can be inside one another, and operators of a condition.
  TplMaxNesting = 100;

type
  TTplTokenKind = (tkText, tkOutput, tkTag);

  // A run of text, or what is between the braces of `{{ }}` and `{% %}`.
  TTplToken = record
    Kind: TTplTokenKind;
    Text: string;
    // For tkOutput and tkTag: the place of the first character of Text, and the column of the
    // opening brace. Not the place of the text for tkText.
    Line: Integer;
    Column: Integer;
    OpenColumn: Integer;
  end;

  // A word of a tag; white space inside quotes does not end it.
  TTplWord = record
    Text: string;
    Column: Integer;
  end;

  TTplTag = record
    Line: Integer;
    Column: Integer;
    Words: TArray<TTplWord>;
  end;

  TTplNamedCycle = record
    Name: string;
    Node: TTplCycleNode;
  end;

  TTplParser = class(TRefObject)
  private
    FEngine: TTemplateEngine;
    FName: string;
    FTokens: TArray<TTplToken>;
    FAt: Integer;
    FDepth: Integer;
    FCode: TTplCode;
    // Whether anything but text came before.
    FSeenTag: Boolean;
    FCycles: TArray<TTplNamedCycle>;
    procedure Fail(const Reason: string; Line, Column: Integer);
    procedure FailTag(const Tag: TTplTag; const Reason: string);
    procedure FailWord(const Tag: TTplTag; Index: Integer; const Reason: string);
    function PlaceOf(const Tag: TTplTag): TTplPlace;
    procedure Split(const Source: string);
    function ReadTag(const Token: TTplToken): TTplTag;
    // Reads nodes up to a tag named in Ends (comma-separated), which goes to Stop.
    function ReadNodes(const Opener: TTplTag; const Ends: string; out Stop: TTplTag): TTplNodes;
    function ReadBody(const Opener: TTplTag; const EndName: string): TTplNodes;
    function ReadExpr(const Text: string; Line, Column: Integer): TTplExpr;
    function ReadOperand(
      const Text: string;
      var At: Integer;
      Line, Column: Integer
    ): TTplOperand;
    function WordExpr(const Tag: TTplTag; Index: Integer): TTplExpr;
    function ReadName(const Tag: TTplTag; Index: Integer): string;
    // The names and values of `name=value` words from Index up to one without `=`.
    procedure ReadAssignments(
      const Tag: TTplTag;
      var Index: Integer;
      Node: TTplWithNode
    );
    procedure FindUserFilter(const Name: string; var Call: TTplFilterCall; out Known: Boolean);
    function ReadCondition(
      const Tag: TTplTag;
      var Index: Integer;
      Binding, Depth: Integer
    ): TTplCondition;
    function ReadTemplateName(const Tag: TTplTag; Index: Integer): TTplExpr;
    function ReadIf(const Tag: TTplTag): TTplNode;
    function ReadFor(const Tag: TTplTag): TTplNode;
    function ReadWith(const Tag: TTplTag): TTplNode;
    function ReadBlock(const Tag: TTplTag): TTplNode;
    function ReadExtends(const Tag: TTplTag): TTplNode;
    function ReadInclude(const Tag: TTplTag): TTplNode;
    function ReadAutoEscape(const Tag: TTplTag): TTplNode;
    function ReadSpaceless(const Tag: TTplTag): TTplNode;
    function ReadCycle(const Tag: TTplTag): TTplNode;
    function ReadValues(const Tag: TTplTag): TTplNode;
    procedure SkipComment(const Tag: TTplTag);
    // Nil for a tag that writes nothing.
    function ReadNode(const Tag: TTplTag): TTplNode;
  public
    constructor Create(const Engine: TTemplateEngine; const Name: string);
    function Run(const Source: string): TTplCode;
  end;

function TplQuote(const S: string): string;
begin
  Result := '`' + S + '`';
end;

function TplIsNameChar(C: Char): Boolean;
begin
  Result := (C = '_') or (C >= #$80) and not C.IsWhiteSpace or
      (C < #$80) and C.IsLetterOrDigit;
end;

function TplIsDigit(C: Char): Boolean;
begin
  Result := (C >= '0') and (C <= '9');
end;

function TplReadFloat(const S: string; out D: Double): Boolean;
begin
  D := 0;
  try
    D := StrToFloat(S);
    Result := True;
  except
    on EConvertError do
      Result := False;
  end;
end;

constructor TTplParser.Create(const Engine: TTemplateEngine; const Name: string);
begin
  inherited Create;
  FEngine := Engine;
  FName := Name;
end;

procedure TTplParser.Fail(const Reason: string; Line, Column: Integer);
begin
  raise ETemplateSyntaxError.Create(Reason, FName, Line, Column);
end;

procedure TTplParser.FailTag(const Tag: TTplTag; const Reason: string);
begin
  Fail(Reason, Tag.Line, Tag.Column);
end;

// Points at the word Index, or past the last word.
procedure TTplParser.FailWord(const Tag: TTplTag; Index: Integer; const Reason: string);
begin
  if Index <= High(Tag.Words) then
    Fail(Reason, Tag.Line, Tag.Words[Index].Column);
  var Last := Tag.Words[High(Tag.Words)];
  Fail(Reason, Tag.Line, Last.Column + Length(Last.Text));
end;

function TTplParser.PlaceOf(const Tag: TTplTag): TTplPlace;
begin
  Result := Default(TTplPlace);
  Result.Name := FName;
  Result.Line := Tag.Line;
  Result.Column := Tag.Column;
end;

// Splits the text into tokens. A `{{`, `{%` or `{#` not closed on its line is text.
procedure TTplParser.Split(const Source: string);
var
  Count, Line, LineStart, From: Integer;

  procedure Add(Kind: TTplTokenKind; const Text: string; Offset, OpenAt: Integer);
  begin
    if Count = Length(FTokens) then
      SetLength(FTokens, Count * 2 + 16);
    FTokens[Count].Kind := Kind;
    FTokens[Count].Text := Text;
    FTokens[Count].Line := Line;
    FTokens[Count].Column := Offset - LineStart + 1;
    FTokens[Count].OpenColumn := OpenAt - LineStart + 1;
    Inc(Count);
  end;

begin
  Count := 0;
  Line := 1;
  LineStart := 0;
  From := 0;
  FTokens := [];
  // The word that ends a `verbatim`, '' outside one
  var Verbatim := '';
  // The end of the line being read, and from where a closer of each kind is known to be missing
  // on it, so that a long line of braces is not searched again and again
  var LineEnd := -1;
  var NoOutput := False;
  var NoTag := False;
  var NoComment := False;
  var At := Source.IndexOf('{');
  while (At >= 0) and (At + 1 < Length(Source)) do
  begin
    // Moves on to the line of At
    while (LineEnd < At) do
    begin
      if LineEnd >= 0 then
      begin
        Inc(Line);
        LineStart := LineEnd + 1;
      end;
      LineEnd := Source.IndexOf(#10, LineStart);
      if LineEnd < 0 then
        LineEnd := Length(Source);
      NoOutput := False;
      NoTag := False;
      NoComment := False;
    end;
    var Kind := Source[At + 2];
    var Stop := -1;
    if (Kind = '{') and not NoOutput then
    begin
      Stop := Source.IndexOf('}}', At + 2, LineEnd - At - 2);
      NoOutput := Stop < 0;
    end
    else if (Kind = '%') and not NoTag then
    begin
      Stop := Source.IndexOf('%}', At + 2, LineEnd - At - 2);
      NoTag := Stop < 0;
    end
    else if (Kind = '#') and not NoComment then
    begin
      Stop := Source.IndexOf('#}', At + 2, LineEnd - At - 2);
      NoComment := Stop < 0;
    end;
    var Inner := '';
    var Offset := At + 2;
    if Stop >= 0 then
    begin
      Inner := Source.Substring(At + 2, Stop - At - 2);
      Offset := Offset + Length(Inner) - Length(TrimLeft(Inner));
      Inner := Trim(Inner);
      if (Verbatim <> '') and ((Kind <> '%') or (Inner <> Verbatim)) then
        Stop := -1;
    end;
    if Stop < 0 then
    begin
      At := Source.IndexOf('{', At + 1);
      Continue;
    end;
    if At > From then
      Add(TTplTokenKind.tkText, Source.Substring(From, At - From), From, From);
    From := Stop + 2;
    if Kind = '{' then
      Add(TTplTokenKind.tkOutput, Inner, Offset, At)
    else if Kind = '%' then
    begin
      Add(TTplTokenKind.tkTag, Inner, Offset, At);
      if Verbatim <> '' then
        Verbatim := ''
      else if (Inner = 'verbatim') or Inner.StartsWith('verbatim ') then
        Verbatim := 'end' + Inner;
    end;
    At := Source.IndexOf('{', From);
  end;
  if From < Length(Source) then
    Add(TTplTokenKind.tkText, Source.Substring(From), From, From);
  SetLength(FTokens, Count);
end;

function TTplParser.ReadTag(const Token: TTplToken): TTplTag;
begin
  Result := Default(TTplTag);
  Result.Line := Token.Line;
  Result.Column := Token.OpenColumn;
  var S := Token.Text;
  var I := 1;
  while I <= Length(S) do
  begin
    if S[I].IsWhiteSpace then
    begin
      Inc(I);
      Continue;
    end;
    var From := I;
    var Quote := #0;
    while (I <= Length(S)) and ((Quote <> #0) or not S[I].IsWhiteSpace) do
    begin
      if Quote = #0 then
      begin
        if (S[I] = '"') or (S[I] = '''') then
          Quote := S[I];
      end
      else if S[I] = '\' then
        Inc(I)
      else if S[I] = Quote then
        Quote := #0;
      Inc(I);
    end;
    var W := Default(TTplWord);
    W.Text := Copy(S, From, I - From);
    W.Column := Token.Column + From - 1;
    Result.Words := Result.Words + [W];
  end;
end;

// ----- Expressions -----

// A constant or a variable at At, which moves past it.
function TTplParser.ReadOperand(
  const Text: string;
  var At: Integer;
  Line, Column: Integer
): TTplOperand;
begin
  Result := Default(TTplOperand);
  Result.Place.Name := FName;
  Result.Place.Line := Line;
  Result.Place.Column := Column + At - 1;
  var From := At;
  if At > Length(Text) then
    Fail('expected a value', Line, Column + At - 1);
  var C := Text[At];
  if (C = '"') or (C = '''') then
  begin
    var S := '';
    Inc(At);
    while (At <= Length(Text)) and (Text[At] <> C) do
    begin
      // `\` keeps a quote or itself; before another character it is a character too
      if (Text[At] = '\') and (At < Length(Text)) and
          ((Text[At + 1] = '\') or (Text[At + 1] = C)) then
        Inc(At);
      S := S + Text[At];
      Inc(At);
    end;
    if At > Length(Text) then
      Fail('the string is not closed', Line, Column + From - 1);
    Inc(At);
    // What the template says is safe
    Result.Value := TplSafe(S);
    Exit;
  end;
  var Next := #0;
  if At < Length(Text) then
    Next := Text[At + 1];
  if TplIsDigit(C) or ((C = '.') and TplIsDigit(Next)) or
      (((C = '-') or (C = '+')) and (TplIsDigit(Next) or (Next = '.'))) then
  begin
    Inc(At);
    while (At <= Length(Text)) and
        (TplIsNameChar(Text[At]) or (Text[At] = '.') or
        (((Text[At] = '-') or (Text[At] = '+')) and
        ((Text[At - 1] = 'e') or (Text[At - 1] = 'E')))) do
      Inc(At);
    var Digits := Copy(Text, From, At - From);
    var N: Int64 := 0;
    var D: Double := 0;
    if Digits.IndexOfAny(['.', 'e', 'E']) >= 0 then
    begin
      // A digit on both sides of the point, as StrToFloat reads it
      var Full := Digits.ToLower.Replace('-.', '-0.').Replace('+.', '+0.').Replace('.e', '.0e');
      if Full.StartsWith('.') then
        Full := '0' + Full;
      if Full.EndsWith('.') then
        Full := Full + '0';
      if not TplReadFloat(Full, D) then
        Fail('invalid number ' + TplQuote(Digits), Line, Column + From - 1);
      Result.Value := D;
    end
    else if TplReadInt64(Digits, N) then
      Result.Value := N
    else
      Fail('invalid number ' + TplQuote(Digits), Line, Column + From - 1);
    Exit;
  end;
  if not TplIsNameChar(C) then
    Fail('expected a value, found ' + TplQuote(Text.Substring(At - 1)), Line, Column + At - 1);
  while True do
  begin
    var Start := At;
    while (At <= Length(Text)) and TplIsNameChar(Text[At]) do
      Inc(At);
    if At = Start then
      Fail('expected a name after `.`', Line, Column + At - 1);
    Result.Path := Result.Path + [Copy(Text, Start, At - Start)];
    if (At > Length(Text)) or (Text[At] <> '.') then
      Break;
    Inc(At);
  end;
  if Length(Result.Path) = 1 then
  begin
    var Name := Result.Path[0];
    if (Name = 'True') or (Name = 'False') then
      Result.Value := Name = 'True'
    else if Name <> 'None' then
      Exit;
    Result.Path := [];
  end;
end;

procedure TTplParser.FindUserFilter(
  const Name: string;
  var Call: TTplFilterCall;
  out Known: Boolean
);
begin
  var User: TTemplateUserFilter := nil;
  Known := FEngine.FFilters.TryGetValue(Name, User);
  Call.User := User;
end;

function TTplParser.ReadExpr(const Text: string; Line, Column: Integer): TTplExpr;
var
  At: Integer;

  procedure SkipSpaces;
  begin
    while (At <= Length(Text)) and Text[At].IsWhiteSpace do
      Inc(At);
  end;

begin
  At := 1;
  Result := TTplExpr.Create;
  Result.Place.Name := FName;
  Result.Place.Line := Line;
  Result.Place.Column := Column;
  Result.Operand := ReadOperand(Text, At, Line, Column);
  while True do
  begin
    SkipSpaces;
    if At > Length(Text) then
      Break;
    if Text[At] <> '|' then
      Fail('unexpected ' + TplQuote(Text.Substring(At - 1)), Line, Column + At - 1);
    Inc(At);
    SkipSpaces;
    var From := At;
    while (At <= Length(Text)) and TplIsNameChar(Text[At]) do
      Inc(At);
    var Name := Copy(Text, From, At - From);
    if Name = '' then
      Fail('expected the name of a filter', Line, Column + At - 1);
    var Call := Default(TTplFilterCall);
    Call.Place := Result.Place;
    Call.Place.Column := Column + From - 1;
    var Known := False;
    var Takes := False;
    var Needs := False;
    FindUserFilter(Name, Call, Known);
    if Known then
    begin
      Takes := Assigned(Call.User.FWithArg);
      Needs := Takes and Call.User.FArgRequired;
    end
    else
      for var F := Low(TTplFilter) to High(TTplFilter) do
        if TplFilterNames[F] = Name then
        begin
          Known := True;
          Call.Builtin := F;
          Needs := F in TplArgRequired;
          Takes := Needs or (F in TplArgOptional);
          if (F in [TTplFilter.tfDefault, TTplFilter.tfDefaultIfNone]) and
              (Length(Result.Filters) = 0) then
            Result.Operand.IsOptional := True;
        end;
    if not Known then
      Fail('unknown filter ' + TplQuote(Name), Line, Column + From - 1);
    if (At <= Length(Text)) and (Text[At] = ':') then
    begin
      if not Takes then
        Fail('the filter ' + TplQuote(Name) + ' takes no argument', Line, Column + At - 1);
      Inc(At);
      Call.HasArg := True;
      Call.Arg := ReadOperand(Text, At, Line, Column);
    end
    else if Needs then
      Fail('the filter ' + TplQuote(Name) + ' needs an argument', Line, Column + From - 1);
    Result.Filters := Result.Filters + [Call];
  end;
end;

function TTplParser.WordExpr(const Tag: TTplTag; Index: Integer): TTplExpr;
begin
  if Index > High(Tag.Words) then
    FailWord(Tag, Index, 'expected a value');
  Result := ReadExpr(Tag.Words[Index].Text, Tag.Line, Tag.Words[Index].Column);
end;

function TTplParser.ReadName(const Tag: TTplTag; Index: Integer): string;
begin
  if Index > High(Tag.Words) then
    FailWord(Tag, Index, 'expected a name');
  Result := Tag.Words[Index].Text;
  for var I := 1 to Length(Result) do
    if not TplIsNameChar(Result[I]) or ((I = 1) and TplIsDigit(Result[I])) then
      FailWord(Tag, Index, 'invalid name ' + TplQuote(Result));
end;

procedure TTplParser.ReadAssignments(
  const Tag: TTplTag;
  var Index: Integer;
  Node: TTplWithNode
);
begin
  while Index <= High(Tag.Words) do
  begin
    var W := Tag.Words[Index];
    var Eq := 1;
    while (Eq <= Length(W.Text)) and TplIsNameChar(W.Text[Eq]) do
      Inc(Eq);
    if (Eq = 1) or (Eq > Length(W.Text)) or (W.Text[Eq] <> '=') then
      Exit;
    if TplIsDigit(W.Text[1]) then
      FailWord(Tag, Index, 'invalid name ' + TplQuote(Copy(W.Text, 1, Eq - 1)));
    Node.Names := Node.Names + [Copy(W.Text, 1, Eq - 1)];
    Node.Exprs := Node.Exprs + [ReadExpr(W.Text.Substring(Eq), Tag.Line, W.Column + Eq)];
    Inc(Index);
  end;
end;

// ----- Conditions -----

// The operator at Index as written after a value, and how many words it has; toValue for none.
function TplOperatorAt(const Tag: TTplTag; Index: Integer; out Count: Integer): TTplOperator;
begin
  Count := 1;
  Result := TTplOperator.toValue;
  if Index > High(Tag.Words) then
    Exit;
  var Next := '';
  if Index < High(Tag.Words) then
    Next := Tag.Words[Index + 1].Text;
  var W := Tag.Words[Index].Text;
  if W = 'or' then
    Result := TTplOperator.toOr
  else if W = 'and' then
    Result := TTplOperator.toAnd
  else if W = 'in' then
    Result := TTplOperator.toIn
  else if (W = 'not') and (Next = 'in') then
  begin
    Result := TTplOperator.toNotIn;
    Count := 2;
  end
  else if (W = 'is') and (Next = 'not') then
  begin
    Result := TTplOperator.toIsNot;
    Count := 2;
  end
  else if W = 'is' then
    Result := TTplOperator.toIs
  else if W = '==' then
    Result := TTplOperator.toEqual
  else if W = '!=' then
    Result := TTplOperator.toNotEqual
  else if W = '<' then
    Result := TTplOperator.toLess
  else if W = '>' then
    Result := TTplOperator.toGreater
  else if W = '<=' then
    Result := TTplOperator.toLessEqual
  else if W = '>=' then
    Result := TTplOperator.toGreaterEqual;
end;

// What to write instead of an operator of Pascal in a condition, '' for other words.
function TplOperatorHint(const W: string): string;
begin
  if W = '=' then
    Result := '; compare with `==`'
  else if W = '<>' then
    Result := '; compare with `!=`'
  else if W.StartsWith('(') then
    Result := '; a condition cannot have parentheses'
  else
    Result := '';
end;

// How tightly an operator binds: or, and, not, in, the comparisons.
function TplBinding(Op: TTplOperator): Integer;
begin
  case Op of
    TTplOperator.toValue: Result := 0;
    TTplOperator.toOr: Result := 1;
    TTplOperator.toAnd: Result := 2;
    TTplOperator.toNot: Result := 3;
    TTplOperator.toIn, TTplOperator.toNotIn: Result := 4;
  else
    Result := 5;
  end;
end;

// Reads a condition whose operators bind more tightly than Binding.
function TTplParser.ReadCondition(
  const Tag: TTplTag;
  var Index: Integer;
  Binding, Depth: Integer
): TTplCondition;
begin
  if Depth > TplMaxNesting then
    FailWord(Tag, Index, 'the condition is too long');
  var Count := 0;
  if Index > High(Tag.Words) then
    FailWord(Tag, Index, 'expected a value');
  Result := TTplCondition.Create;
  if Tag.Words[Index].Text = 'not' then
  begin
    Inc(Index);
    Result.Op := TTplOperator.toNot;
    Result.Left := ReadCondition(Tag, Index, TplBinding(TTplOperator.toNot), Depth + 1);
  end
  else
  begin
    if TplOperatorAt(Tag, Index, Count) <> TTplOperator.toValue then
      FailWord(Tag, Index, 'expected a value, found ' + TplQuote(Tag.Words[Index].Text));
    if Tag.Words[Index].Text.StartsWith('(') then
      FailWord(
        Tag,
        Index,
        'expected a value, found ' + TplQuote(Tag.Words[Index].Text) +
            TplOperatorHint(Tag.Words[Index].Text)
      );
    Result.Op := TTplOperator.toValue;
    Result.Expr := WordExpr(Tag, Index);
    Inc(Index);
  end;
  // The operators in a row make the tree deeper too
  while True do
  begin
    var Op := TplOperatorAt(Tag, Index, Count);
    if TplBinding(Op) <= Binding then
      Break;
    Inc(Depth);
    if Depth > TplMaxNesting then
      FailWord(Tag, Index, 'the condition is too long');
    Index := Index + Count;
    var Both := TTplCondition.Create;
    Both.Op := Op;
    Both.Left := Result;
    Both.Right := ReadCondition(Tag, Index, TplBinding(Op), Depth);
    Result := Both;
  end;
end;

// ----- Tags -----

// The names in a list `'elif,else,endif'` as a message shows them.
function TplShownEnds(const Ends: string): string;
begin
  Result := '`' + Ends.Replace(',', '`, `') + '`';
  var Last := Result.LastIndexOf(', ');
  if Last >= 0 then
    Result := Result.Substring(0, Last) + ' or ' + Result.Substring(Last + 2);
end;

function TTplParser.ReadNodes(
  const Opener: TTplTag;
  const Ends: string;
  out Stop: TTplTag
): TTplNodes;
begin
  Result := [];
  Stop := Default(TTplTag);
  Inc(FDepth);
  // The template itself is the first level
  if FDepth > TplMaxNesting + 1 then
    FailTag(Opener, 'tags are nested too deeply');
  var EndNames := Ends.Split([',']);
  var Count := 0;
  while FAt <= High(FTokens) do
  begin
    var Token := FTokens[FAt];
    Inc(FAt);
    var Node: TTplNode := nil;
    case Token.Kind of
      TTplTokenKind.tkText:
      begin
        var T := TTplTextNode.Create;
        T.Text := Token.Text;
        Node := T;
      end;
      TTplTokenKind.tkOutput:
      begin
        FSeenTag := True;
        if Token.Text = '' then
          Fail('`{{ }}` has no value', Token.Line, Token.OpenColumn);
        var O := TTplOutputNode.Create;
        O.Expr := ReadExpr(Token.Text, Token.Line, Token.Column);
        Node := O;
      end;
    else
      var Tag := ReadTag(Token);
      if Length(Tag.Words) = 0 then
        FailTag(Tag, '`{% %}` has no tag');
      var Name := Tag.Words[0].Text;
      if Ends <> '' then
        for var E in EndNames do
          if Name = E then
          begin
            Stop := Tag;
            Dec(FDepth);
            SetLength(Result, Count);
            Exit;
          end;
      Node := ReadNode(Tag);
      if Node = nil then
      begin
        if (Name <> 'comment') and (Name <> 'verbatim') then
        begin
          if Name.StartsWith('end') or (Name = 'else') or (Name = 'elif') or
              (Name = 'empty') then
          begin
            if Ends = '' then
              FailTag(Tag, TplQuote(Name) + ' without its opening tag');
            FailTag(Tag, 'expected ' + TplShownEnds(Ends) + ', found ' + TplQuote(Name));
          end;
          FailTag(Tag, 'unknown tag ' + TplQuote(Name));
        end;
        Continue;
      end;
      Node.Place := PlaceOf(Tag);
      FSeenTag := True;
    end;
    if Count = Length(Result) then
      SetLength(Result, Count * 2 + 4);
    Result[Count] := Node;
    Inc(Count);
  end;
  if Ends <> '' then
    FailTag(
      Opener,
      'the tag ' + TplQuote(Opener.Words[0].Text) + ' is not closed: expected ' +
          TplShownEnds(Ends)
    );
  SetLength(Result, Count);
  Dec(FDepth);
end;

function TTplParser.ReadBody(const Opener: TTplTag; const EndName: string): TTplNodes;
begin
  var Stop := Default(TTplTag);
  Result := ReadNodes(Opener, EndName, Stop);
  if (Length(Stop.Words) > 1) and (EndName <> 'endblock') then
    FailWord(Stop, 1, TplQuote(EndName) + ' takes no arguments');
  if (EndName = 'endblock') and (Length(Stop.Words) > 1) and
      ((Length(Stop.Words) > 2) or (Stop.Words[1].Text <> Opener.Words[1].Text)) then
    FailWord(Stop, 1, 'expected ' + TplQuote('endblock ' + Opener.Words[1].Text));
end;

function TTplParser.ReadIf(const Tag: TTplTag): TTplNode;
begin
  var N := TTplIfNode.Create;
  Result := N;
  var Current := Tag;
  while True do
  begin
    var Name := Current.Words[0].Text;
    var Ends := 'elif,else,endif';
    if Name = 'else' then
    begin
      if Length(Current.Words) > 1 then
        FailWord(Current, 1, '`else` takes no arguments; write `elif` for another condition');
      Ends := 'endif';
    end
    else
    begin
      var Index := 1;
      N.Conditions := N.Conditions + [ReadCondition(Current, Index, 0, 0)];
      if Index <= High(Current.Words) then
        FailWord(
          Current,
          Index,
          'unexpected ' + TplQuote(Current.Words[Index].Text) +
              TplOperatorHint(Current.Words[Index].Text)
        );
    end;
    var Stop := Default(TTplTag);
    N.Bodies := N.Bodies + [ReadNodes(Tag, Ends, Stop)];
    if Stop.Words[0].Text = 'endif' then
    begin
      if Length(Stop.Words) > 1 then
        FailWord(Stop, 1, '`endif` takes no arguments');
      Break;
    end;
    Current := Stop;
  end;
end;

function TTplParser.ReadFor(const Tag: TTplTag): TTplNode;
begin
  var N := TTplForNode.Create;
  Result := N;
  // The names are separated by commas, with or without spaces
  var Index := 1;
  var WantName := True;
  while (Index <= High(Tag.Words)) and (WantName or (Tag.Words[Index].Text <> 'in')) do
  begin
    var W := Tag.Words[Index];
    var From := 1;
    for var I := 1 to Length(W.Text) + 1 do
      if (I > Length(W.Text)) or (W.Text[I] = ',') then
      begin
        if I > From then
        begin
          if not WantName then
            Fail('expected `in`', Tag.Line, W.Column + From - 1);
          var Part := Default(TTplTag);
          Part.Line := Tag.Line;
          var P := W;
          P.Text := Copy(W.Text, From, I - From);
          P.Column := W.Column + From - 1;
          Part.Words := [P];
          N.Names := N.Names + [ReadName(Part, 0)];
          WantName := False;
        end;
        if I <= Length(W.Text) then
        begin
          if WantName then
            Fail('expected a name', Tag.Line, W.Column + I - 1);
          WantName := True;
        end;
        From := I + 1;
      end;
    Inc(Index);
  end;
  if WantName then
    FailWord(Tag, Index, 'expected a name');
  if Index > High(Tag.Words) then
    FailWord(Tag, Index, 'expected `in`');
  N.List := WordExpr(Tag, Index + 1);
  Index := Index + 2;
  if (Index <= High(Tag.Words)) and (Tag.Words[Index].Text = 'reversed') then
  begin
    N.Reversed := True;
    Inc(Index);
  end;
  if Index <= High(Tag.Words) then
    FailWord(Tag, Index, 'unexpected ' + TplQuote(Tag.Words[Index].Text));
  var Stop := Default(TTplTag);
  N.Body := ReadNodes(Tag, 'empty,endfor', Stop);
  if Length(Stop.Words) > 1 then
    FailWord(Stop, 1, TplQuote(Stop.Words[0].Text) + ' takes no arguments');
  if Stop.Words[0].Text = 'empty' then
    N.EmptyBody := ReadBody(Tag, 'endfor');
end;

function TTplParser.ReadWith(const Tag: TTplTag): TTplNode;
begin
  var N := TTplWithNode.Create;
  Result := N;
  // Also the older `with value as name`
  if (Length(Tag.Words) = 4) and (Tag.Words[2].Text = 'as') then
  begin
    N.Names := [ReadName(Tag, 3)];
    N.Exprs := [WordExpr(Tag, 1)];
  end
  else
  begin
    var Index := 1;
    ReadAssignments(Tag, Index, N);
    if (Index <= High(Tag.Words)) or (Length(N.Names) = 0) then
      FailWord(Tag, Index, 'expected `name=value`');
  end;
  N.Body := ReadBody(Tag, 'endwith');
end;

function TTplParser.ReadBlock(const Tag: TTplTag): TTplNode;
begin
  var N := TTplBlockNode.Create;
  Result := N;
  if Length(Tag.Words) = 1 then
    FailWord(Tag, 1, 'expected the name of the block');
  if Length(Tag.Words) > 2 then
    FailWord(Tag, 2, 'unexpected ' + TplQuote(Tag.Words[2].Text));
  N.Name := Tag.Words[1].Text;
  for var B in FCode.Blocks do
    if B.Name = N.Name then
      FailWord(Tag, 1, 'the block ' + TplQuote(N.Name) + ' is already in this template');
  FCode.Blocks := FCode.Blocks + [N];
  N.Body := ReadBody(Tag, 'endblock');
end;

// The name after `extends` or `include`. A constant starting with `./` or `../` is relative to
// the directory of this template.
function TTplParser.ReadTemplateName(const Tag: TTplTag; Index: Integer): TTplExpr;
begin
  if Index > High(Tag.Words) then
    FailWord(Tag, Index, 'expected the name of a template');
  Result := WordExpr(Tag, Index);
  if (Length(Result.Operand.Path) > 0) or (Length(Result.Filters) > 0) or
      not TplIsText(Result.Operand.Value) then
    Exit;
  var Name := TplToText(Result.Operand.Value);
  if not Name.StartsWith('./') and not Name.StartsWith('../') then
    Exit;
  var Parts := FName.Split(['/']);
  if Length(Parts) > 0 then
    SetLength(Parts, Length(Parts) - 1);
  for var Part in Name.Split(['/']) do
    if Part = '..' then
    begin
      if Length(Parts) = 0 then
        FailWord(Tag, Index, TplQuote(Name) + ' is outside the root of the templates');
      SetLength(Parts, Length(Parts) - 1);
    end
    else if Part <> '.' then
      Parts := Parts + [Part];
  Result.Operand.Value := TplSafe(TplJoinStrings(Parts, '/'));
end;

function TTplParser.ReadExtends(const Tag: TTplTag): TTplNode;
begin
  if FSeenTag or (FDepth > 1) then
    FailTag(Tag, '`extends` must be the first tag of the template');
  var N := TTplExtendsNode.Create;
  N.Parent := ReadTemplateName(Tag, 1);
  if Length(Tag.Words) > 2 then
    FailWord(Tag, 2, 'unexpected ' + TplQuote(Tag.Words[2].Text));
  FCode.Extends := N;
  Result := N;
end;

function TTplParser.ReadInclude(const Tag: TTplTag): TTplNode;
begin
  var N := TTplIncludeNode.Create;
  Result := N;
  N.Template := ReadTemplateName(Tag, 1);
  var Index := 2;
  while Index <= High(Tag.Words) do
  begin
    var W := Tag.Words[Index].Text;
    if (W = 'only') and not N.Only then
    begin
      N.Only := True;
      Inc(Index);
    end
    else if (W = 'with') and (Length(N.Names) = 0) then
    begin
      Inc(Index);
      ReadAssignments(Tag, Index, N);
      if Length(N.Names) = 0 then
        FailWord(Tag, Index, 'expected `name=value`');
    end
    else
      FailWord(Tag, Index, 'unexpected ' + TplQuote(W));
  end;
end;

function TTplParser.ReadAutoEscape(const Tag: TTplTag): TTplNode;
begin
  var N := TTplAutoEscapeNode.Create;
  Result := N;
  if (Length(Tag.Words) <> 2) or
      ((Tag.Words[1].Text <> 'on') and (Tag.Words[1].Text <> 'off')) then
    FailWord(Tag, 1, '`autoescape` takes `on` or `off`');
  N.Escaping := Tag.Words[1].Text = 'on';
  N.Body := ReadBody(Tag, 'endautoescape');
end;

function TTplParser.ReadSpaceless(const Tag: TTplTag): TTplNode;
begin
  var N := TTplSpacelessNode.Create;
  Result := N;
  if Length(Tag.Words) > 1 then
    FailWord(Tag, 1, '`spaceless` takes no arguments');
  N.Body := ReadBody(Tag, 'endspaceless');
end;

function TTplParser.ReadCycle(const Tag: TTplTag): TTplNode;
begin
  var Count := Length(Tag.Words);
  if Count < 2 then
    FailWord(Tag, 1, 'expected a value');
  // One name alone is a cycle declared before
  if Count = 2 then
  begin
    for var C in FCycles do
      if C.Name = Tag.Words[1].Text then
      begin
        var Again := TTplCycleAgainNode.Create;
        Again.Cycle := C.Node;
        Exit(Again);
      end;
    FailWord(Tag, 1, 'no cycle is named ' + TplQuote(Tag.Words[1].Text));
  end;
  var N := TTplCycleNode.Create;
  Result := N;
  if (Count > 4) and (Tag.Words[Count - 1].Text = 'silent') and
      (Tag.Words[Count - 3].Text = 'as') then
  begin
    N.Silent := True;
    Dec(Count);
  end;
  if (Count > 3) and (Tag.Words[Count - 2].Text = 'as') then
  begin
    N.VarName := ReadName(Tag, Count - 1);
    Dec(Count, 2);
    var Named := Default(TTplNamedCycle);
    Named.Name := N.VarName;
    Named.Node := N;
    FCycles := [Named] + FCycles;
  end;
  for var I := 1 to Count - 1 do
    N.Exprs := N.Exprs + [WordExpr(Tag, I)];
end;

// `firstof` and `now`.
function TTplParser.ReadValues(const Tag: TTplTag): TTplNode;
begin
  var N := TTplValueNode.Create;
  Result := N;
  N.IsNow := Tag.Words[0].Text = 'now';
  var Count := Length(Tag.Words);
  if (Count > 3) and (Tag.Words[Count - 2].Text = 'as') then
  begin
    N.VarName := ReadName(Tag, Count - 1);
    Dec(Count, 2);
  end;
  if Count < 2 then
    FailWord(Tag, 1, 'expected a value');
  if N.IsNow and (Count > 2) then
    FailWord(Tag, 2, 'unexpected ' + TplQuote(Tag.Words[2].Text));
  for var I := 1 to Count - 1 do
    N.Exprs := N.Exprs + [WordExpr(Tag, I)];
end;

procedure TTplParser.SkipComment(const Tag: TTplTag);
begin
  while FAt <= High(FTokens) do
  begin
    var Token := FTokens[FAt];
    Inc(FAt);
    if (Token.Kind = TTplTokenKind.tkTag) and (Token.Text = 'endcomment') then
      Exit;
  end;
  FailTag(Tag, 'the tag `comment` is not closed: expected `endcomment`');
end;

function TTplParser.ReadNode(const Tag: TTplTag): TTplNode;
begin
  var Name := Tag.Words[0].Text;
  Result := nil;
  if Name = 'extends' then
    Exit(ReadExtends(Tag));
  if Name = 'comment' then
  begin
    SkipComment(Tag);
    Exit;
  end;
  FSeenTag := True;
  if Name = 'if' then
    Result := ReadIf(Tag)
  else if Name = 'for' then
    Result := ReadFor(Tag)
  else if Name = 'with' then
    Result := ReadWith(Tag)
  else if Name = 'block' then
    Result := ReadBlock(Tag)
  else if Name = 'include' then
    Result := ReadInclude(Tag)
  else if Name = 'autoescape' then
    Result := ReadAutoEscape(Tag)
  else if Name = 'spaceless' then
    Result := ReadSpaceless(Tag)
  else if Name = 'cycle' then
    Result := ReadCycle(Tag)
  else if (Name = 'firstof') or (Name = 'now') then
    Result := ReadValues(Tag)
  else if Name = 'verbatim' then
  begin
    // Split left a text and the end, or nothing more when the end is missing
    var T := TTplTextNode.Create;
    if (FAt <= High(FTokens)) and (FTokens[FAt].Kind = TTplTokenKind.tkText) then
    begin
      T.Text := FTokens[FAt].Text;
      Inc(FAt);
    end;
    if FAt > High(FTokens) then
      FailTag(Tag, 'the tag `verbatim` is not closed');
    Inc(FAt);
    Result := T;
  end;
end;

function TTplParser.Run(const Source: string): TTplCode;
begin
  FCode := TTplCode.Create;
  Split(Source);
  var Stop := Default(TTplTag);
  FCode.Nodes := ReadNodes(Stop, '', Stop);
  Result := FCode;
end;
