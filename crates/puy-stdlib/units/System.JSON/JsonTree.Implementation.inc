type
  TJsonTreeBuilder = record
  private
    FRoot: TJSONValue;
    FContainers: TArray<TJSONValue>;
    FDepth: Integer;
  public
    procedure Add(const Name: string; const Node: TJSONValue);
    procedure CloseContainer;
    property Root: TJSONValue read FRoot;
  end;

procedure TJsonTreeBuilder.Add(const Name: string; const Node: TJSONValue);
begin
  if FDepth = 0 then
    FRoot := Node
  else
  begin
    var Parent := FContainers[FDepth - 1];
    if Parent is TJSONObject then
      TJSONObject(Parent).AddPair(Name, Node)
    else
      TJSONArray(Parent).AddElement(Node);
  end;
  if (Node is TJSONObject) or (Node is TJSONArray) then
  begin
    if FDepth = Length(FContainers) then
      SetLength(FContainers, FDepth * 2 + 1);
    FContainers[FDepth] := Node;
    Inc(FDepth);
  end;
end;

procedure TJsonTreeBuilder.CloseContainer;
begin
  Dec(FDepth);
  FContainers[FDepth] := nil;
end;

// Builds the tree of the tokens of Reader. The containers being filled are kept on two stacks
// (an object or an array at each depth, the other nil), so that adding a value needs no type
// test. With dkError the reader has refused duplicate keys, so a pair is appended without
// looking the key up (the index of a large object is built when the object is closed).
function ReadJsonTree(const Reader: TJsonTextReader): TJSONValue;
begin
  Result := nil;
  var Objects: TArray<TJSONObject> := nil;
  var Arrays: TArray<TJSONArray> := nil;
  var Depth := 0;
  var Name := '';
  var Unique := Reader.Options.DuplicateKeys = TJSONDuplicateKeys.dkError;
  while Reader.Read do
  begin
    var Node: TJSONValue;
    case Reader.TokenType of
      TJsonToken.PropertyName:
        begin
          Name := Reader.Text;
          Continue;
        end;
      TJsonToken.EndObject:
        begin
          Dec(Depth);
          Objects[Depth].IndexParsed;
          Objects[Depth] := nil;
          Continue;
        end;
      TJsonToken.EndArray:
        begin
          Dec(Depth);
          Arrays[Depth] := nil;
          Continue;
        end;
      TJsonToken.StartObject: Node := TJSONObject.Create;
      TJsonToken.StartArray: Node := TJSONArray.Create;
      TJsonToken.&String: Node := TJSONString.Create(Reader.Text);
      TJsonToken.Integer, TJsonToken.Float: Node := TJSONNumber.CreateToken(Reader.Text);
      TJsonToken.Boolean:
        if Reader.Text = 'true' then
          Node := TJSONTrue.Create
        else
          Node := TJSONFalse.Create;
      TJsonToken.Null: Node := TJSONNull.Create;
      else Continue;
    end;
    if Depth = 0 then
      Result := Node
    else if Objects[Depth - 1] <> nil then
    begin
      if Unique then
        Objects[Depth - 1].AddParsed(Name, Node)
      else
        Objects[Depth - 1].AddPair(Name, Node);
    end
    else
      Arrays[Depth - 1].Append(Node);
    case Reader.TokenType of
      TJsonToken.StartObject, TJsonToken.StartArray:
        begin
          if Depth = Length(Objects) then
          begin
            SetLength(Objects, Depth * 2 + 1);
            SetLength(Arrays, Depth * 2 + 1);
          end;
          if Reader.TokenType = TJsonToken.StartObject then
            Objects[Depth] := TJSONObject(Node)
          else
            Arrays[Depth] := TJSONArray(Node);
          Inc(Depth);
        end;
    end;
  end;
end;

const
  JsonDomMaxDepth = 512;

type
  TJsonWalkEvent = record
    Node: TJSONValue;
    Name: string;
    HasName: Boolean;
    Closing: Boolean;
  end;

  TJsonWalk = record
  private type
    TFrame = record
      Node: TJSONValue;
      NextChild: Integer;
    end;
  private
    FFrames: TArray<TFrame>;
    FDepth: Integer;
    FRoot: TJSONValue;
  public
    // Emit each value once, then another event on leaving each container.
    function Next(out Event: TJsonWalkEvent): Boolean;
  end;

function TJsonWalk.Next(out Event: TJsonWalkEvent): Boolean;
begin
  Event := Default(TJsonWalkEvent);
  if FRoot <> nil then
  begin
    Event.Node := FRoot;
    FRoot := nil;
  end
  else
  begin
    if FDepth = 0 then
      Exit(False);
    var Top := FDepth - 1;
    var Container := FFrames[Top].Node;
    var Index := FFrames[Top].NextChild;
    if Container is TJSONObject then
    begin
      var Obj := TJSONObject(Container);
      if Index < Obj.Count then
      begin
        var Pair := Obj.Pairs[Index];
        Event.HasName := True;
        Event.Name := Pair.FName;
        Event.Node := Pair.JsonValue;
      end
      else
        Event.Closing := True;
    end
    else
    begin
      var Arr := TJSONArray(Container);
      if Index < Arr.Count then
        Event.Node := Arr[Index]
      else
        Event.Closing := True;
    end;
    if Event.Closing then
    begin
      Event.Node := Container;
      FFrames[Top].Node := nil;
      Dec(FDepth);
      Exit(True);
    end;
    Inc(FFrames[Top].NextChild);
  end;

  if (Event.Node is TJSONObject) or (Event.Node is TJSONArray) then
  begin
    if FDepth >= JsonDomMaxDepth then
      raise EJSONException.Create(JsonDepthError(JsonDomMaxDepth));
    if FDepth = Length(FFrames) then
      SetLength(FFrames, FDepth * 2 + 1);
    FFrames[FDepth].Node := Event.Node;
    FFrames[FDepth].NextChild := 0;
    Inc(FDepth);
  end;
  Result := True;
end;

function CopyJsonNode(const Node: TJSONValue): TJSONValue;
begin
  if Node is TJSONObject then
    Exit(TJSONObject.Create);
  if Node is TJSONArray then
    Exit(TJSONArray.Create);
  if Node is TJSONString then
    Exit(TJSONString.Create(Node.Value));
  if Node is TJSONNumber then
    Exit(TJSONNumber.CreateToken(Node.Value));
  if Node is TJSONTrue then
    Exit(TJSONTrue.Create);
  if Node is TJSONFalse then
    Exit(TJSONFalse.Create);
  if Node is TJSONBool then
    Exit(TJSONBool.Create(TJSONBool(Node).AsBoolean));
  if Node is TJSONNull then
    Exit(TJSONNull.Create);
  raise EJSONException.Create('unsupported JSON value class ' + Node.ClassName);
end;

function JsonValueKind(const Node: TJSONValue): string;
begin
  if Node is TJSONObject then
    Exit('object');
  if Node is TJSONArray then
    Exit('array');
  if Node is TJSONString then
    Exit('string');
  if Node is TJSONNumber then
    Exit('number');
  if Node is TJSONBool then
    Exit('boolean');
  if Node is TJSONNull then
    Exit('null');
  Result := Node.ClassName;
end;
