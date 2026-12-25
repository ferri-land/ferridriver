Feature: Frames
  What is in a frame is named as in the frame.

  Scenario: Use a frame
    Given I am on "/frames/one-frame.html"
    Then I should see the "Frame Content" heading in the "child" frame
    When I click the "Click in frame" button in the "child" frame
    Then I should see the "Clicked!" button in the "child" frame

  Scenario: Two frames
    Given I am on "/frames/two-frames.html"
    Then I should see 2 frames
    When I click the button in the "second" frame
    Then I should see the "Clicked!" button in the "second" frame
    But I should not see the "Clicked!" button in the "first" frame
