package com.nirapad.field

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import com.nirapad.field.ui.FieldApp
import com.nirapad.field.ui.theme.NirapadTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            NirapadTheme {
                FieldApp()
            }
        }
    }
}
