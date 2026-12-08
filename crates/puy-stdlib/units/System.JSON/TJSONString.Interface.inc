type
  TJSONString = class(TJSONValue)
  private
    FText: string;
  protected
    function GetText: string; override;
  public
    constructor Create(const Value: string);
  end;
