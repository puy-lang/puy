type
  TJSONBool = class(TJSONValue)
  private
    FBoolean: Boolean;
  protected
    function GetText: string; override;
  public
    constructor Create(Value: Boolean);
    property AsBoolean: Boolean read FBoolean;
  end;

  TJSONTrue = class(TJSONBool)
  public
    constructor Create;
  end;

  TJSONFalse = class(TJSONBool)
  public
    constructor Create;
  end;
