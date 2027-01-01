package dev.flint

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.*
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.mockito.Mockito.*
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
// Explicit width/height can stall text-field dialogs (robolectric/robolectric#8460).
@Config(sdk = [35])
class ProfileScreenTest {
    @get:Rule val ui = composeScreenRule()
    private val model = mock(FlintModel::class.java)
    private val user = Person("id", "sam", "Sam", "online", "", status = "Working")

    @Before fun display() {
        ui.setContent {
            CompositionLocalProvider(LocalFlintModel provides model) {
                MaterialTheme { ProfileScreen(FlintState(user = user), model) }
            }
        }
    }

    @Test fun cancellingSignOutKeepsTheSessionUntilExplicitConfirmation() {
        ui.onNodeWithText("Sign out").performScrollTo().performClick()
        ui.onNodeWithText("Sign out?").assertExists()
        ui.onNodeWithText("Cancel").performClick()
        ui.onNodeWithText("Sign out?").assertDoesNotExist()
        verify(model, never()).signOut()
        ui.onNodeWithText("Sign out").performClick()
        ui.onNode(hasText("Sign out") and hasAnyAncestor(isDialog())).performClick()
        verify(model).signOut()
    }

    @Test fun statusVisibilityIsSubmittedOnlyWithAnEligibleName() {
        val save = ui.onNodeWithText("Save")
        save.performScrollTo().assertIsNotEnabled()
        val name = ui.onNode(hasSetTextAction() and hasText(user.name))
        name.performTextReplacement("   ")
        ui.onNodeWithText("Hidden").performScrollTo().performClick()
        save.assertIsNotEnabled()
        ui.onNode(hasSetTextAction() and hasText("   ")).performTextReplacement("Sandy")
        save.performScrollTo().assertIsEnabled().performClick()
        verify(model).updateProfile("Sandy", "Working", "hidden", 0, "", "")
    }

    @Test fun malformedColorCannotBeAppliedAndCancelDiscardsValidDraft() {
        ui.onNodeWithContentDescription("Custom profile color").performScrollTo().performClick()
        val field = ui.onNode(hasSetTextAction() and hasAnyAncestor(isDialog()))
        field.performTextReplacement("#ZZ0000")
        ui.onNodeWithText("Apply colors").assertIsNotEnabled()
        field.performTextReplacement("#1100aa")
        ui.onNodeWithText("Apply colors").assertIsEnabled()
        ui.onNodeWithText("Cancel").performClick()
        ui.onNodeWithText("Save").performScrollTo().assertIsNotEnabled()
    }
}
