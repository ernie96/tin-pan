package land.melendez.tinpan

import android.app.Activity
import android.os.Bundle
import android.widget.ScrollView
import android.widget.TextView

/** A page of text to read: lyrics, a song's details, the plan. Back closes it. */
class TextActivity : Activity() {
    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        title = intent.getStringExtra(TITLE)
        val pad = (16 * resources.displayMetrics.density).toInt()
        val text = TextView(this).apply {
            text = intent.getStringExtra(TEXT)
            setTextIsSelectable(true)
            setPadding(pad, pad, pad, pad)
        }
        setContentView(ScrollView(this).apply {
            fitsSystemWindows = true
            addView(text)
        })
    }

    companion object {
        const val TITLE = "title"
        const val TEXT = "text"
    }
}
