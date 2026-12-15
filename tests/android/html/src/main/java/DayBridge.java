// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0
package dev.daybrite.day.bridge;
import dev.daybrite.day.piece.webview.DayWebView;
import android.webkit.WebView;
public class DayBridge extends androidx.fragment.app.FragmentActivity {
    public static DayBridge ctx;
    WebView web;
    int step;
    static final String BASE="https://org.example.reader/?day-document-id=1";
    @Override public void onCreate(android.os.Bundle state) {
        super.onCreate(state);
        ctx = this;
        web=(WebView)DayWebView.makeWebView(1,"",BASE,0,"",1,false,true,0,"",false,0,"");
        setContentView(web);
        DayWebView.loadHtml(web,BASE,"<!doctype html><base href='https://publisher.invalid/story/'><a href='next'>find-fixture</a>");
    }
    public static void nativeOnEvent(long id,int kind,double num,String text) {
        android.util.Log.i("HtmlFixture",num+" "+text);
        if(num==0 && BASE.equals(text)) {
            if(ctx.step++==0) DayWebView.webCommand(ctx.web,4,"");
            else DayWebView.evalJs(ctx.web,1,"day-web-data:{\"operation\":\"find\",\"text\":\"find-fixture\"}");
        } else if(num==1 && text.equals("1\u001ftrue")) {
            ctx.web.evaluateJavascript("document.querySelector('a').click()",null);
        } else if(num==-1 && text.equals("https://publisher.invalid/story/next")) {
            android.util.Log.i("HtmlFixture","PASS");
            ctx.finish();
        }
    }
}
