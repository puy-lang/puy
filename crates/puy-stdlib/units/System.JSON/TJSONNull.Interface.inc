type
  TJSONNull = class(TJSONValue)
  protected
    function GetText: string; override;
  public
    constructor Create;
  end;
