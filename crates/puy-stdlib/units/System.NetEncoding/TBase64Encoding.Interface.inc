type
  TBase64Encoding = class(TNetEncoding)
  private
    FCharsPerLine: Integer;
    FLineSeparator: TBytes;
  protected
    function EncodeBytes(const Input: TBytes): TBytes; override;
    function DecodeBytes(const Input: TBytes): TBytes; override;
  public
    constructor Create; overload;
    constructor Create(CharsPerLine: Integer; const LineSeparator: string = #13#10); overload;
  end;

  TBase64URLEncoding = class(TNetEncoding)
  protected
    function EncodeBytes(const Input: TBytes): TBytes; override;
    function DecodeBytes(const Input: TBytes): TBytes; override;
  end;
