program SingleCalleeLifecycle;

// Virtual calls from a constructor, `AfterConstruction`, `BeforeDestruction` and a destructor:
// `Name` is overridden by a class in use and looked up, `Kind` only by a class the program does
// not use and called directly (docs/design/inlining.md 3.13).

type
  TBase = class
  public
    constructor Create;
    destructor Destroy; override;
    procedure AfterConstruction; override;
    procedure BeforeDestruction; override;
    function Name: string; virtual;
    function Kind: string; virtual;
  end;

  TChild = class(TBase)
  public
    function Name: string; override;
  end;

  TUnused = class(TBase)
  public
    function Kind: string; override;
  end;

constructor TBase.Create;
begin
  WriteLn('Create ', Name, ' ', Kind);
end;

destructor TBase.Destroy;
begin
  WriteLn('Destroy ', Name, ' ', Kind);
  inherited;
end;

procedure TBase.AfterConstruction;
begin
  WriteLn('AfterConstruction ', Name, ' ', Kind);
end;

procedure TBase.BeforeDestruction;
begin
  WriteLn('BeforeDestruction ', Name, ' ', Kind);
end;

function TBase.Name: string;
begin
  Result := 'base';
end;

function TBase.Kind: string;
begin
  Result := 'kind';
end;

function TChild.Name: string;
begin
  Result := 'child';
end;

function TUnused.Kind: string;
begin
  Result := 'unused';
end;

begin
  TBase.Create.Free;
  TChild.Create.Free;
end.
