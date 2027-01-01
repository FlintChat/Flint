package dev.flint

import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.test.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.mockito.Mockito.*
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w400dp-h800dp")
class CredentialsScreenTest {
    @get:Rule val ui = composeScreenRule()

    private fun show(): FlintModel {
        val model = mock(FlintModel::class.java)
        `when`(model.rememberedIdentifier).thenReturn("sam")
        `when`(model.rememberSession).thenReturn(true)
        ui.setContent { MaterialTheme { Credentials(FlintState(), model) } }
        return model
    }

    @Test fun rememberedIdentifierAndOptOutAreUsedWhenSubmittingFromKeyboard() {
        val model = show()
        ui.onNodeWithText("Remember me").assertIsOn().performClick().assertIsOff()
        ui.onNodeWithTag("password").performTextInput("example-only")
        ui.onNodeWithTag("password").performImeAction()
        verify(model).signIn("sam", "example-only", false, false)
    }

    @Test fun changingModeClearsRecoveryHintAndResetsPasswordVisibility() {
        val model = show()
        ui.onNodeWithText("Forgot password?").performClick()
        ui.onNodeWithText("Password recovery will be available", substring = true).assertExists()
        ui.onNodeWithTag("password").performTextInput("example-only")
        ui.onNodeWithContentDescription("Show password").performClick()
        ui.onNodeWithContentDescription("Hide password").assertExists()
        ui.onNodeWithText("Sign up").performClick()
        ui.onNodeWithText("Password recovery will be available", substring = true).assertDoesNotExist()
        ui.onNodeWithContentDescription("Show password").assertExists()
        ui.onNodeWithText("Remember me").assertDoesNotExist()
        ui.onNodeWithText("Create account").performClick()
        ui.onNodeWithText("Enter your password.").assertExists()
        verify(model).clearNotice()
        verify(model, never()).signIn(anyString(), anyString(), anyBoolean(), anyBoolean())
    }

    @Test fun registrationSubmitsOnlyAtTheMinimumLength() {
        val model = show()
        ui.onNodeWithText("Sign up").performClick()
        ui.onNodeWithTag("password").performTextInput("1234567")
        ui.onNodeWithText("Create account").performClick()
        ui.onNodeWithText("Use at least 8 characters.").assertExists()
        verify(model, never()).signIn(anyString(), anyString(), anyBoolean(), anyBoolean())
        ui.onNodeWithTag("password").performTextReplacement("12345678")
        ui.onNodeWithText("Create account").performClick()
        ui.onNodeWithText("Use at least 8 characters.").assertDoesNotExist()
        verify(model).signIn("sam", "12345678", true, true)
    }
}
