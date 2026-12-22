using Microsoft.Web.WebView2.Core;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace AliasAgent.Desktop;

// No path-reading RPC. Only the desktop editor receives this one-use input callback.
internal static class LocalVideoInput
{
    internal static bool Trusted(string expected, string source) =>
        Uri.TryCreate(source, UriKind.Absolute, out var page)
        && page.Scheme == "http" && page.Host == "127.0.0.1"
        && page.GetLeftPart(UriPartial.Authority) == new Uri(expected).GetLeftPart(UriPartial.Authority)
        && page.AbsolutePath is "/" or "/index.html";

    internal static string? DefaultWorkspace(string profile,string dataRoot) =>
        profile=="daily" ? Environment.GetEnvironmentVariable("USERPROFILE") : Path.Combine(dataRoot,"workspace");

    internal static async Task<byte[]> Read(string path, string? workspace, string? root)
    {
        if (string.IsNullOrWhiteSpace(path) || path.Any(char.IsControl) ||
            System.IO.Path.GetExtension(path).ToLowerInvariant() is not (".mp4" or ".wav" or ".flac" or ".mp3") ||
            path.StartsWith('\\') || path.StartsWith('/') || path[2..].Contains(':') ||
            (Path.IsPathRooted(path) && !Path.IsPathFullyQualified(path))) throw new IOException();
        if (!Path.IsPathFullyQualified(path))
            path = Path.Combine(!string.IsNullOrEmpty(workspace) ? workspace :
                root ?? throw new IOException(), path);
        if (!Regex.IsMatch(path, @"^[A-Za-z]:[\\/]") || path[2..].Contains(':')) throw new IOException();
        var full = Path.GetFullPath(path);
        if (new DriveInfo(Path.GetPathRoot(full)!).DriveType is not (DriveType.Fixed or DriveType.Removable)) throw new IOException();
        // Reject device aliases and network redirections before opening the stream.
        var current=Path.GetPathRoot(full)!;
        foreach (var component in full[current.Length..].Split(Path.DirectorySeparatorChar))
        {
            if (Regex.IsMatch(component,@"^(con|prn|aux|nul|com\d|lpt\d)(\.|$)",RegexOptions.IgnoreCase)) throw new IOException();
            current=Path.Combine(current,component);
            var attributes=File.GetAttributes(current);
            if ((attributes & (FileAttributes.Device|FileAttributes.ReparsePoint|FileAttributes.Offline))!=0)
                throw new IOException();
        }
        await using var file=new FileStream(full,FileMode.Open,FileAccess.Read,FileShare.Read,65536,true);
        if (!file.CanSeek || file.Length is <=0 or >33554432) throw new IOException();
        var bytes=new byte[(int)file.Length];
        await file.ReadExactlyAsync(bytes);
        return bytes;
    }

    internal static async Task Connect(CoreWebView2 web, Func<string> url, string? root)
    {
        var secret=Guid.NewGuid().ToString("N");
        var navigation=0;
        web.NavigationStarting+=(_,_)=>navigation++;
        // The capture listener runs before React. RPC text, history, synthetic
        // input and a later trusted keystroke on prefilled text cannot opt in.
        await web.AddScriptToExecuteOnDocumentCreatedAsync($$$"""
        (()=>{
          if(self!==top || location.hostname!=='127.0.0.1')return;
          const send=chrome.webview.postMessage.bind(chrome.webview);
          const edits=new WeakMap();
          document.addEventListener('beforeinput',e=>{
            const el=e.target;
            if(!e.isTrusted||el.id!=='group-draft'||el!==document.activeElement)return;
            const g=el.closest('[data-workspace-editor="groupComposer"]');
            if(!g)return;
            const old=edits.get(el);
            edits.set(el,{group:g.dataset.workspaceId,before:el.value,start:el.selectionStart,end:el.selectionEnd,
              trusted:!el.value||old?.value===el.value&&old?.group===g.dataset.workspaceId});
          },true);
          document.addEventListener('input',e=>{
            const el=e.target, prev=edits.get(el);
            if(!prev||prev.before===undefined||!e.isTrusted||el!==document.activeElement||!['insertFromPaste','insertText','insertCompositionText'].includes(e.inputType))return;
            const text=el.value, group=prev.group, inserted=text.slice(prev.start,text.length-(prev.before.length-prev.end));
            if(prev.trusted)edits.set(el,{value:text,group});else edits.delete(el);
            let used=false;
            Object.defineProperty(e,'takeLocalMp4',{value:(token,path,workspace)=>{
              const g=el.closest('[data-workspace-editor="groupComposer"]');
              if(used||!e.eventPhase||!g||g.dataset.workspaceId!==group||el.value!==text||
                 !(prev.trusted?text:inserted).includes(path)||!inserted)return false;
              used=true;
              send({kind:'desktop.video',secret:'{{{secret}}}',token,path,workspace,group});
              return true;
            }});
          },true);
        })();
        """);
        web.WebMessageReceived+=async (_,e)=>{
            var generation=navigation;
            string? token=null;
            try
            {
                if (!Trusted(url(),e.Source) || !Trusted(url(),web.Source)) return;
                using var doc=JsonDocument.Parse(e.WebMessageAsJson);
                var msg=doc.RootElement;
                if (msg.GetProperty("kind").GetString()!="desktop.video" || msg.GetProperty("secret").GetString()!=secret) return;
                token=msg.GetProperty("token").GetString();
                if (!Guid.TryParse(token,out var parsedToken) || string.IsNullOrEmpty(msg.GetProperty("group").GetString())) return;
                var path=msg.GetProperty("path").GetString()!;
                var workspace=msg.GetProperty("workspace").GetString();
                var data=await Task.Run(()=>Read(path,workspace,root));
                for (var offset=0;offset<data.Length;offset+=262144)
                {
                    if (generation!=navigation || !Trusted(url(),web.Source)) return;
                    var size=Math.Min(262144,data.Length-offset);
                    web.PostWebMessageAsJson(JsonSerializer.Serialize(new{token,offset,data=Convert.ToBase64String(data,offset,size),done=offset+size==data.Length}));
                }
            }
            catch (Exception)
            {
                try {
                    if (token!=null && generation==navigation && Trusted(url(),web.Source))
                        web.PostWebMessageAsJson(JsonSerializer.Serialize(new{token,error=true}));
                } catch (Exception) { /* the window has already closed */ }
            }
        };
    }
}
