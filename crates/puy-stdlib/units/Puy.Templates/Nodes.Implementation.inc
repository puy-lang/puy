// The parts of a loaded template and how they are rendered (docs/spec/stdlib/Puy.Templates/
// README.md chapters 2, 3 and 6).

const
  // How deep templates can be included in one another, and how long a chain of `extends` can be.
  TplMaxDepth = 100;
  // How deep blocks can be inside one another, counting the ones of included templates and those
  // `block.super` renders: a block and the one inside it can call each other through it.
  TplMaxBlockDepth = 1000;

type
  // A place in a template.
  TTplPlace = record
    Name: string;
    Line: Integer;
    Column: Integer;
  end;

  // A constant (Path is empty) or a variable.
  TTplOperand = record
    Place: TTplPlace;
    Path: TArray<string>;
    Value: TValue;
    // A `default` takes the value: nothing is missing without the variable.
    IsOptional: Boolean;
  end;

  TTplFilterCall = record
    Place: TTplPlace;
    Builtin: TTplFilter;
    // Nil for a built-in filter.
    User: TTemplateUserFilter;
    HasArg: Boolean;
    Arg: TTplOperand;
  end;

  TTplState = class;

  // `value|filter:argument`
  TTplExpr = class(TRefObject)
  public
    Place: TTplPlace;
    Operand: TTplOperand;
    Filters: TArray<TTplFilterCall>;
    function Eval(S: TTplState): TValue;
  end;

  TTplNode = class abstract(TRefObject)
  public
    Place: TTplPlace;
    procedure Render(S: TTplState); virtual; abstract;
  end;

  TTplNodes = TArray<TTplNode>;

  TTplBlockNode = class(TTplNode)
  public
    Name: string;
    Body: TTplNodes;
    procedure Render(S: TTplState); override;
  end;

  TTplExtendsNode = class(TTplNode)
  public
    Parent: TTplExpr;
    procedure Render(S: TTplState); override;
  end;

  // A loaded template.
  TTplCode = class(TTemplateCode)
  public
    Nodes: TTplNodes;
    // Every block in it, also those inside other tags.
    Blocks: TArray<TTplBlockNode>;
    // Nil when it extends nothing.
    Extends: TTplExtendsNode;
  end;

  // The versions of a block along the chain of `extends`, the most derived first.
  TTplBlockChain = class(TRefObject)
  public
    Name: string;
    Versions: TArray<TTplBlockNode>;
  end;

  // The variable `block`.
  TTplBlockState = class(TRefObject)
  public
    Chain: TTplBlockChain;
    Level: Integer;
    // The blocks of the template it is in: `block` is also seen from an included template,
    // which has blocks of its own.
    Blocks: TArray<TTplBlockChain>;
  end;

  TTplCyclePosition = record
    Node: TTplNode;
    Index: Integer;
  end;

  // One rendering.
  TTplState = class(TRefObject)
  private
    FEngine: TTemplateEngine;
    // Nil inside an `include` with `only`.
    FContext: TTemplateContext;
    FOut: TStringBuilder;
    FEscaping: Boolean;
    FDepth: Integer;
    FBlockDepth: Integer;
    // The variables set by the tags, the innermost last; those before FFloor are not visible.
    FNames: TArray<string>;
    FValues: TArray<TValue>;
    FCount: Integer;
    FFloor: Integer;
    FBlocks: TArray<TTplBlockChain>;
    FCycles: TArray<TTplCyclePosition>;
    // The missing references are not written to the trace: known after the first.
    FUntraced: Boolean;
    // Those written. Nil before the first.
    FTraced: TDictionary<string, Integer>;
    function FindVariable(const Name: string; out Missing: Boolean): TValue;
    procedure TraceMissing(const Operand: TTplOperand; Part: Integer; IsNil: Boolean);
    function ChainOf(const Name: string): TTplBlockChain;
  public
    constructor Create(const Engine: TTemplateEngine; const Context: TTemplateContext);
    destructor Destroy; override;
    procedure Push(const Name: string; const Value: TValue);
    procedure PopTo(Count: Integer);
    // Sets a variable where a tag set it, or adds it to the innermost scope.
    procedure SetVariable(const Name: string; const Value: TValue);
    function Resolve(const Operand: TTplOperand): TValue;
    procedure Write(const V: TValue);
    procedure RenderNodes(const Nodes: TTplNodes);
    // What Nodes write.
    function Capture(const Nodes: TTplNodes): string;
    procedure RenderBlock(const Chain: TTplBlockChain; Level: Integer);
    procedure RenderCode(Code: TTplCode);
    function Load(const Name: TTplExpr; const Place: TTplPlace): TTplCode;
    // The next index of a `cycle` with Count values.
    function NextOfCycle(Node: TTplNode; Count: Integer): Integer;
  end;

  TTplTextNode = class(TTplNode)
  public
    Text: string;
    procedure Render(S: TTplState); override;
  end;

  TTplOutputNode = class(TTplNode)
  public
    Expr: TTplExpr;
    procedure Render(S: TTplState); override;
  end;

  TTplOperator = (
    toValue,
    toOr,
    toAnd,
    toNot,
    toIn,
    toNotIn,
    toIs,
    toIsNot,
    toEqual,
    toNotEqual,
    toLess,
    toGreater,
    toLessEqual,
    toGreaterEqual
  );

  // The condition of an `if`: Expr for toValue, else one or two conditions.
  TTplCondition = class(TRefObject)
  public
    Op: TTplOperator;
    Expr: TTplExpr;
    Left: TTplCondition;
    Right: TTplCondition;
    function Eval(S: TTplState): TValue;
  end;

  TTplIfNode = class(TTplNode)
  public
    Conditions: TArray<TTplCondition>;
    // One more than the conditions when there is an `else`.
    Bodies: TArray<TTplNodes>;
    procedure Render(S: TTplState); override;
  end;

  TTplForNode = class(TTplNode)
  public
    Names: TArray<string>;
    List: TTplExpr;
    Reversed: Boolean;
    Body: TTplNodes;
    EmptyBody: TTplNodes;
    procedure Assign(S: TTplState; const Item: TValue; Base: Integer);
    procedure Render(S: TTplState); override;
  end;

  TTplWithNode = class(TTplNode)
  public
    Names: TArray<string>;
    Exprs: TArray<TTplExpr>;
    Body: TTplNodes;
    procedure Render(S: TTplState); override;
  end;

  TTplIncludeNode = class(TTplWithNode)
  public
    Template: TTplExpr;
    Only: Boolean;
    procedure Render(S: TTplState); override;
  end;

  TTplAutoEscapeNode = class(TTplNode)
  public
    Escaping: Boolean;
    Body: TTplNodes;
    procedure Render(S: TTplState); override;
  end;

  TTplSpacelessNode = class(TTplNode)
  public
    Body: TTplNodes;
    procedure Render(S: TTplState); override;
  end;

  TTplCycleNode = class(TTplNode)
  public
    Exprs: TArray<TTplExpr>;
    // '' without `as`.
    VarName: string;
    Silent: Boolean;
    procedure Render(S: TTplState); override;
  end;

  // `{% cycle name %}`: moves the cycle declared with `as name` on.
  TTplCycleAgainNode = class(TTplNode)
  public
    Cycle: TTplCycleNode;
    procedure Render(S: TTplState); override;
  end;

  // `firstof`, and `now` (Exprs holds the format).
  TTplValueNode = class(TTplNode)
  public
    Exprs: TArray<TTplExpr>;
    VarName: string;
    IsNow: Boolean;
    procedure Render(S: TTplState); override;
  end;

procedure TplFail(const Reason: string; const Place: TTplPlace);
begin
  raise ETemplateError.Create(Reason, Place.Name, Place.Line, Place.Column);
end;

{ TTplExpr }

// Strings go to a user's filter unmarked, also those in a list.
function TplPlain(const V: TValue): TValue;
begin
  if TplIsSafe(V) then
    Result := TplToText(V)
  else if V.IsType<TArray<TValue>> then
  begin
    var Items: TArray<TValue> := [];
    SetLength(Items, V.GetArrayLength);
    for var I := 0 to High(Items) do
      Items[I] := TplPlain(V.GetArrayElement(I));
    Result := TplList(Items);
  end
  else
    Result := V;
end;

function TTplExpr.Eval(S: TTplState): TValue;
begin
  Result := S.Resolve(Operand);
  for var I := 0 to High(Filters) do
  begin
    var Arg := TValue.Empty;
    if Filters[I].HasArg then
      Arg := S.Resolve(Filters[I].Arg);
    var User := Filters[I].User;
    if User = nil then
      try
        Result := TplApply(Filters[I].Builtin, Result, Filters[I].HasArg, Arg, S.FEscaping);
      except
        on E: TTplProblem do
          TplFail(E.Message, Filters[I].Place);
      end
    else if Assigned(User.FPlain) then
      Result := TplNormal(User.FPlain(TplPlain(Result)))
    else
      Result := TplNormal(User.FWithArg(TplPlain(Result), TplPlain(Arg)));
  end;
end;

{ TTplState }

constructor TTplState.Create(const Engine: TTemplateEngine; const Context: TTemplateContext);
begin
  inherited Create;
  FEngine := Engine;
  FContext := Context;
  FOut := TStringBuilder.Create;
  FEscaping := True;
end;

destructor TTplState.Destroy;
begin
  FOut.Free;
  FTraced.Free;
  inherited;
end;

procedure TTplState.Push(const Name: string; const Value: TValue);
begin
  if FCount = Length(FNames) then
  begin
    SetLength(FNames, FCount * 2 + 8);
    SetLength(FValues, FCount * 2 + 8);
  end;
  FNames[FCount] := Name;
  FValues[FCount] := Value;
  Inc(FCount);
end;

procedure TTplState.PopTo(Count: Integer);
begin
  while FCount > Count do
  begin
    Dec(FCount);
    FValues[FCount] := TValue.Empty;
  end;
end;

procedure TTplState.SetVariable(const Name: string; const Value: TValue);
begin
  for var I := FCount - 1 downto FFloor do
    if FNames[I] = Name then
    begin
      FValues[I] := Value;
      Exit;
    end;
  Push(Name, Value);
end;

// Empty, with Missing, when there is none.
function TTplState.FindVariable(const Name: string; out Missing: Boolean): TValue;
begin
  Missing := False;
  for var I := FCount - 1 downto FFloor do
    if FNames[I] = Name then
      Exit(FValues[I]);
  Result := TValue.Empty;
  Missing := (FContext = nil) or not FContext.Find(Name, Result);
end;

// Writes to the trace, if there is one (docs/spec/trace.md), that the part Part of a variable is
// missing or, when IsNil, that the part before it has no value: once in a rendering for each. Not
// called when FUntraced.
procedure TTplState.TraceMissing(const Operand: TTplOperand; Part: Integer; IsNil: Boolean);
begin
  FUntraced := not TraceEnabled('template');
  if FUntraced or Operand.IsOptional then
    Exit;
  var Message := 'not found';
  // The last part of the path to write
  var At := Part;
  if IsNil then
  begin
    Message := 'no value';
    At := Part - 1;
  end;
  var Place := Operand.Place;
  var Id := Format('%d:%d:%d:%s:%s', [Place.Line, Place.Column, At, Message, Place.Name]);
  if FTraced = nil then
    FTraced := TDictionary<string, Integer>.Create;
  if not FTraced.TryAdd(Id, At) then
    Exit;
  if Place.Name = '' then
    Place.Name := '<template>';
  WriteTrace(
    'template',
    Message,
    Place.Name,
    Place.Line,
    Place.Column,
    ['name', 'at'],
    [TplJoinStrings(Operand.Path, '.'), TplJoinStrings(Copy(Operand.Path, 0, At + 1), '.')]
  );
end;

function TTplState.Resolve(const Operand: TTplOperand): TValue;
begin
  if Length(Operand.Path) = 0 then
    Exit(Operand.Value);
  var IsMissing := False;
  Result := FindVariable(Operand.Path[0], IsMissing);
  if IsMissing then
  begin
    if not FUntraced then
      TraceMissing(Operand, 0, False);
    Exit;
  end;
  if Length(Operand.Path) = 1 then
    Exit;
  if (Result.Kind = TTypeKind.tkClass) and (Result.AsObject is TTplBlockState) then
  begin
    var B := TTplBlockState(Result.AsObject);
    Result := TValue.Empty;
    if (Length(Operand.Path) = 2) and (Operand.Path[1] = 'name') then
      Result := B.Chain.Name
    else if (Length(Operand.Path) = 2) and (Operand.Path[1] = 'super') and
        (B.Level < High(B.Chain.Versions)) then
    begin
      var Outer := FOut;
      var Blocks := FBlocks;
      FOut := TStringBuilder.Create;
      try
        FBlocks := B.Blocks;
        RenderBlock(B.Chain, B.Level + 1);
        Result := TplSafe(FOut.ToString);
      finally
        FOut.Free;
        FOut := Outer;
        FBlocks := Blocks;
      end;
    end
    else if FUntraced then
      Exit
    else if (Operand.Path[1] <> 'name') and (Operand.Path[1] <> 'super') then
      TraceMissing(Operand, 1, False)
    else if Length(Operand.Path) > 2 then
      TraceMissing(Operand, 2, False);
    // `super` without a parent is empty, not missing
    Exit;
  end;
  var Missing := 0;
  Result := TplFollow(Result, Operand.Path, 1, Missing);
  if Missing < 0 then
    Exit;
  if not FUntraced then
    TraceMissing(Operand, Missing, Result.Kind = TTypeKind.tkUnknown);
  Result := TValue.Empty;
end;

procedure TTplState.Write(const V: TValue);
begin
  FOut.Append(TplWritten(V, FEscaping));
end;

procedure TTplState.RenderNodes(const Nodes: TTplNodes);
begin
  for var I := 0 to High(Nodes) do
    Nodes[I].Render(Self);
end;

function TTplState.Capture(const Nodes: TTplNodes): string;
begin
  var Outer := FOut;
  FOut := TStringBuilder.Create;
  try
    RenderNodes(Nodes);
    Result := FOut.ToString;
  finally
    FOut.Free;
    FOut := Outer;
  end;
end;

function TTplState.ChainOf(const Name: string): TTplBlockChain;
begin
  for var I := 0 to High(FBlocks) do
    if FBlocks[I].Name = Name then
      Exit(FBlocks[I]);
  Result := nil;
end;

procedure TTplState.RenderBlock(const Chain: TTplBlockChain; Level: Integer);
begin
  var Base := FCount;
  var B := TTplBlockState.Create;
  B.Chain := Chain;
  B.Level := Level;
  B.Blocks := FBlocks;
  if FBlockDepth >= TplMaxBlockDepth then
    TplFail('blocks are nested too deeply', Chain.Versions[Level].Place);
  Inc(FBlockDepth);
  Push('block', B);
  RenderNodes(Chain.Versions[Level].Body);
  PopTo(Base);
  Dec(FBlockDepth);
end;

function TTplState.Load(const Name: TTplExpr; const Place: TTplPlace): TTplCode;
begin
  if FDepth >= TplMaxDepth then
    TplFail('templates are nested too deeply', Place);
  var V := Name.Eval(Self);
  if not TplIsText(V) then
    TplFail('the name of the template is not a string', Name.Place);
  Result := TTplCode(FEngine.FindCode(TplToText(V)));
  if Result = nil then
    raise ETemplateNotFound.Create(
      'template `' + TplToText(V) + '` not found',
      Place.Name,
      Place.Line,
      Place.Column
    );
end;

// Renders a template with the ones it extends. Its blocks and cycles are its own.
procedure TTplState.RenderCode(Code: TTplCode);
begin
  var Blocks := FBlocks;
  var Cycles := FCycles;
  var Depth := FDepth;
  FBlocks := [];
  FCycles := [];
  while True do
  begin
    for var B in Code.Blocks do
    begin
      var Chain := ChainOf(B.Name);
      if Chain = nil then
      begin
        Chain := TTplBlockChain.Create;
        Chain.Name := B.Name;
        FBlocks := FBlocks + [Chain];
      end;
      Chain.Versions := Chain.Versions + [B];
    end;
    if Code.Extends = nil then
      Break;
    // Only text and comments can come before `extends`
    for var Node in Code.Nodes do
    begin
      if Node = Code.Extends then
        Break;
      Node.Render(Self);
    end;
    Code := Load(Code.Extends.Parent, Code.Extends.Place);
    Inc(FDepth);
  end;
  RenderNodes(Code.Nodes);
  FBlocks := Blocks;
  FCycles := Cycles;
  FDepth := Depth;
end;

function TTplState.NextOfCycle(Node: TTplNode; Count: Integer): Integer;
begin
  for var I := 0 to High(FCycles) do
    if FCycles[I].Node = Node then
    begin
      Result := (FCycles[I].Index + 1) mod Count;
      FCycles[I].Index := Result;
      Exit;
    end;
  var P := Default(TTplCyclePosition);
  P.Node := Node;
  FCycles := FCycles + [P];
  Result := 0;
end;

{ The nodes }

procedure TTplTextNode.Render(S: TTplState);
begin
  S.FOut.Append(Text);
end;

procedure TTplOutputNode.Render(S: TTplState);
begin
  S.Write(Expr.Eval(S));
end;

procedure TTplBlockNode.Render(S: TTplState);
begin
  S.RenderBlock(S.ChainOf(Name), 0);
end;

procedure TTplExtendsNode.Render(S: TTplState);
begin
  // RenderCode goes on with the parent instead
end;

// Whether A is in B: a part of a string, an item of a list, a key of a dictionary. False when B
// holds nothing or cannot hold A.
function TplIsIn(const A, B: TValue; out Found: Boolean): Boolean;
begin
  Found := False;
  if TplIsText(B) then
  begin
    Result := TplIsText(A);
    if Result then
      Found := TplToText(B).Contains(TplToText(A));
    Exit;
  end;
  if B.Kind = TTypeKind.tkUnknown then
    Exit(False);
  if (B.Kind = TTypeKind.tkClass) and TplIsText(A) then
  begin
    if B.AsObject is TJSONObject then
    begin
      Found := TJSONObject(B.AsObject).Get(TplToText(A)) <> nil;
      Exit(True);
    end;
  end;
  var Items: TArray<TValue> := [];
  Result := TplItems(B, Items);
  for var I in Items do
    if TplEqual(A, I) then
    begin
      Found := True;
      Exit;
    end;
end;

function TTplCondition.Eval(S: TTplState): TValue;
begin
  case Op of
    TTplOperator.toValue: Exit(Expr.Eval(S));
    TTplOperator.toOr: Exit(TplTrue(Left.Eval(S)) or TplTrue(Right.Eval(S)));
    TTplOperator.toAnd: Exit(TplTrue(Left.Eval(S)) and TplTrue(Right.Eval(S)));
    TTplOperator.toNot: Exit(not TplTrue(Left.Eval(S)));
  end;
  var A := Left.Eval(S);
  var B := Right.Eval(S);
  var Found := False;
  case Op of
    TTplOperator.toIn: Result := TplIsIn(A, B, Found) and Found;
    TTplOperator.toNotIn: Result := TplIsIn(A, B, Found) and not Found;
    TTplOperator.toIs, TTplOperator.toEqual: Result := TplEqual(A, B);
    TTplOperator.toIsNot, TTplOperator.toNotEqual: Result := not TplEqual(A, B);
    TTplOperator.toLess: Result := TplCompare(A, B) < 0;
    TTplOperator.toGreater: Result := TplCompare(A, B) = 1;
    TTplOperator.toLessEqual: Result := TplCompare(A, B) <= 0;
  else
    Result := TplCompare(A, B) in [0, 1];
  end;
end;

procedure TTplIfNode.Render(S: TTplState);
begin
  for var I := 0 to High(Conditions) do
    if TplTrue(Conditions[I].Eval(S)) then
    begin
      S.RenderNodes(Bodies[I]);
      Exit;
    end;
  if Length(Bodies) > Length(Conditions) then
    S.RenderNodes(Bodies[High(Bodies)]);
end;

// Sets the variables of the loop, at Base in the stack, to Item or its parts.
procedure TTplForNode.Assign(S: TTplState; const Item: TValue; Base: Integer);
begin
  if Length(Names) = 1 then
  begin
    S.FValues[Base] := Item;
    Exit;
  end;
  var Parts: TArray<TValue> := [];
  if (Item.Kind = TTypeKind.tkRecord) and not TplIsSafe(Item) and TplShape(Item).IsPair then
    Parts := [TplPairPart(Item, 'key'), TplPairPart(Item, 'value')]
  else if not TplItems(Item, Parts) then
    Parts := [Item];
  if Length(Parts) <> Length(Names) then
    TplFail(
      'the loop has ' + IntToStr(Length(Names)) + ' variables, but an item has ' +
          IntToStr(Length(Parts)) + ' part(s)',
      Place
    );
  for var I := 0 to High(Parts) do
    S.FValues[Base + I] := Parts[I];
end;

procedure TTplForNode.Render(S: TTplState);
begin
  var V := List.Eval(S);
  var Items: TArray<TValue> := [];
  if not TplItems(V, Items) then
    TplFail('cannot loop over `' + TRttiContext.Create.GetType(V.TypeInfo).Name + '`', List.Place);
  if Length(Items) = 0 then
  begin
    S.RenderNodes(EmptyBody);
    Exit;
  end;
  var Loop := TTplForLoop.Create;
  Loop.Count := Length(Items);
  var IsOutermost := False;
  var Outer := S.FindVariable('forloop', IsOutermost);
  if not IsOutermost then
    Loop.Parent := Outer;
  var Base := S.FCount;
  S.Push('forloop', Loop);
  for var Name in Names do
    S.Push(Name, TValue.Empty);
  for var I := 0 to High(Items) do
  begin
    Loop.Index := I;
    if Reversed then
      Assign(S, Items[High(Items) - I], Base + 1)
    else
      Assign(S, Items[I], Base + 1);
    S.RenderNodes(Body);
  end;
  S.PopTo(Base);
end;

// The values of all the variables are read before the first is set.
procedure TplPushAll(S: TTplState; const Names: TArray<string>; const Values: TArray<TValue>);
begin
  for var I := 0 to High(Names) do
    S.Push(Names[I], Values[I]);
end;

function TplEvalAll(S: TTplState; const Exprs: TArray<TTplExpr>): TArray<TValue>;
begin
  SetLength(Result, Length(Exprs));
  for var I := 0 to High(Exprs) do
    Result[I] := Exprs[I].Eval(S);
end;

procedure TTplWithNode.Render(S: TTplState);
begin
  var Base := S.FCount;
  TplPushAll(S, Names, TplEvalAll(S, Exprs));
  S.RenderNodes(Body);
  S.PopTo(Base);
end;

procedure TTplIncludeNode.Render(S: TTplState);
begin
  var Code := S.Load(Template, Place);
  var Values := TplEvalAll(S, Exprs);
  var Base := S.FCount;
  var Floor := S.FFloor;
  var Context := S.FContext;
  if Only then
  begin
    S.FFloor := Base;
    S.FContext := nil;
  end;
  TplPushAll(S, Names, Values);
  Inc(S.FDepth);
  S.RenderCode(Code);
  Dec(S.FDepth);
  S.PopTo(Base);
  S.FFloor := Floor;
  S.FContext := Context;
end;

procedure TTplAutoEscapeNode.Render(S: TTplState);
begin
  var Outer := S.FEscaping;
  S.FEscaping := Escaping;
  S.RenderNodes(Body);
  S.FEscaping := Outer;
end;

// S without the white space between `>` and `<` and around it.
function TplSpaceless(const Source: string): string;
begin
  var S := Trim(Source);
  Result := '';
  var From := 1;
  var I := 1;
  while I <= Length(S) do
  begin
    if (S[I] = '>') and (I < Length(S)) and S[I + 1].IsWhiteSpace then
    begin
      var Next := I + 1;
      while (Next <= Length(S)) and S[Next].IsWhiteSpace do
        Inc(Next);
      if (Next <= Length(S)) and (S[Next] = '<') then
      begin
        Result := Result + Copy(S, From, I - From + 1);
        From := Next;
      end;
      I := Next;
    end
    else
      Inc(I);
  end;
  Result := Result + S.Substring(From - 1);
end;

procedure TTplSpacelessNode.Render(S: TTplState);
begin
  S.FOut.Append(TplSpaceless(S.Capture(Body)));
end;

procedure TTplCycleNode.Render(S: TTplState);
begin
  var V := Exprs[S.NextOfCycle(Self, Length(Exprs))].Eval(S);
  if VarName <> '' then
    S.SetVariable(VarName, V);
  if not Silent then
    S.Write(V);
end;

procedure TTplCycleAgainNode.Render(S: TTplState);
begin
  Cycle.Render(S);
end;

procedure TTplValueNode.Render(S: TTplState);
begin
  var V := TValue.Empty;
  if IsNow then
  begin
    // Escaped like any value, unless the format was written in the template
    var Format := Exprs[0].Eval(S);
    V := TplString(TplFormatDate(TplToText(Format), Now), TplIsSafe(Format));
  end
  else
    for var E in Exprs do
    begin
      V := E.Eval(S);
      if TplTrue(V) then
        Break;
      V := TValue.Empty;
    end;
  if VarName <> '' then
    S.SetVariable(VarName, V)
  else
    S.Write(V);
end;
